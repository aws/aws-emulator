// SPDX-License-Identifier: CC0-1.0

//! The MODEL VALIDATION a resource provider runs on the declaration it is handed, before it
//! calls the service that owns the type.
//!
//! ## The rule this module implements
//!
//! What a resource provider is given is its type's MODEL — the resource's property document —
//! and it validates that document against the type's own schema before it makes a single
//! call. A property the schema marks REQUIRED that the document does not carry fails that
//! validation, so the resource fails with the schema validator's own sentence naming the
//! member that is not there ([`reason`]), and NOTHING is asked of the service that owns the
//! type: no resource is created anywhere, and the deployment is rolled back carrying that
//! sentence on the resource's own failed event — CloudFormation reports what the provider
//! worded, inside the envelope every handler refusal is quoted in
//! ([`super::handler_failure_reason`]).
//!
//! The sentence is the validator's, not this service's: its fixed text is the validator's own
//! wording, its LOCATION is the place in the validated document the failure is about ([`ROOT`]
//! for a property of the type itself, which is the document's root), and its one other
//! variable part is the member the schema names.
//!
//! CloudFormation reports the very same omission in a sentence of ITS own in the stage BEFORE
//! this one ([`crate::state::property_validation`], whose `Required property [<member>] not
//! found` fails the operation before any resource is created, where that stage covers the
//! type and the request did not turn it off). This one is the provider's, so it is reached
//! where the resource would have been created: the resource records its own failure, as a
//! deployment that got that far does.
//!
//! ## What this stage judges, and what it deliberately leaves alone
//!
//! [`REQUIRED_PROPERTIES`] is a catalogue: one row per resource type, carrying the properties
//! that type's entry in the "AWS resource and property types reference" of the CloudFormation
//! User Guide publishes with "Required: Yes" that this stage judges — the ones its provider
//! cannot build the create's request without, which are the members the owning API declares
//! required on that call, less the name CloudFormation generates for a declaration that
//! states none ([`crate::state::template::physical_name`]).
//!
//! It is deliberately PARTIAL and fail-open, as the pre-deployment catalogue beside it is: a
//! property no row names, and a type with no row at all, are left to the type's own arm and to
//! the service that owns it, which is the authority on everything this stage is not. A
//! declaration this stage passes is still provisioned and still judged there.
//!
//! Only PRESENCE is judged by the first of the two catalogues here, because presence is what
//! a schema's `required` states. A property the document carries whose VALUE the type does not
//! admit is a different failure of the same validation, and the one form of it this stage
//! judges is a property whose value the schema constrains to a published SET
//! ([`ENUMERATED_PROPERTIES`]): a declared value outside that set — membership being the rows'
//! own [`crate::state::property_validation::ConstrainedProperty::admits`] — fails the resource
//! at the LOCATION of that property, with the validator's own sentence for the constraint that
//! failed ([`enum_reason`]) — so a value no resource of the type could ever have is refused by
//! the provider rather than sent to the owning service or admitted as the template's business.
//! A value outside a numeric RANGE the schema states is judged here, by the third catalogue
//! ([`BOUNDED_PROPERTIES`]): the sentence is the same one, naming the location of that property
//! and the bound keyword that failed ([`range_reason`]). A value outside the LENGTH or the
//! SPELLING the schema states for a TEXT property is the same question once more, judged by the
//! fourth ([`TEXT_PROPERTIES`]) and reported in that same sentence, naming the keyword the value
//! broke — `minLength`, `maxLength` or `pattern` — with one clause for each of them a value
//! breaks at once ([`text_reason`]). A property no row of any of them names is left where that
//! value is read, as the rest of this stage's partiality is.
//!
//! A text constraint is stated about one INSTANCE of the validated document, and the location the
//! validator names is that instance's own JSON POINTER ([`TextProperty::path`]): the property
//! itself for a constraint on a property of the type, a member path for one on a value nested
//! inside a structure the type declares, and the pointer of the ITEM — its index included — for a
//! schema that constrains the items of a list ([`TextProperty::broken_clauses`]). The question is
//! the same one in every position; only the pointer differs.
//!
//! A published SET is stated by a type's schema in one of two shapes, and which one it is decides
//! what the validator SAYS about a value outside it: as a constraint on the property itself
//! ([`ENUMERATED_PROPERTIES`], reported as that one failed keyword), or as one SUBSCHEMA of a
//! composition beside the one that gives the value its type ([`COMPOSED_SET_PROPERTIES`],
//! reported as a composition the value matched only one subschema of, with the failed keyword as
//! the cause under it — [`composed_enum_reason`]). Membership is the same question in both, and
//! is asked once ([`first_property_outside`]).
//!
//! Both of those questions are asked a second time, of other types, by the PRE-DEPLOYMENT
//! stage ([`crate::state::property_validation`]), which refuses the OPERATION rather than
//! failing the resource. The two stages carry their own disjoint catalogues for that reason:
//! which stage judges a given type's property decides whether a client's `CreateStack` is
//! refused outright or its stack rolls back carrying the resource's failure.
//!
//! One question this stage asks is not the schema validator's at all: a handler that refuses
//! the declaration for stating a READ-ONLY property of its type
//! ([`crate::state::template::REFUSED_READ_ONLY_PROPERTIES`]) checked the model itself, so the
//! text is that handler's own ([`read_only_reason`], in the form that handler states it in)
//! rather than the validator's. It is
//! asked FIRST, because a declaration stating a value the type computes is one the handler
//! stops at before it validates anything else about the document.

use ::serde_json::Value;

use crate::state::property_validation::ConstrainedProperty;

use super::Refusal;

/// One resource type's required properties, as this stage judges them.
#[derive(Debug, Clone, Copy)]
pub(super) struct RequiredProperties {
    /// The resource type, as a template declares it.
    pub(super) resource_type: &'static str,
    /// The properties its schema marks required, in the order the type's reference publishes
    /// them (alphabetically) — which is observable only in which property a declaration
    /// missing several of them is reported for.
    pub(super) required: &'static [&'static str],
}

/// The types whose provider's model validation this stage runs — see the module docs for what
/// a row carries and where it comes from.
pub(super) const REQUIRED_PROPERTIES: &[RequiredProperties] = &[
    // `AWS::AppConfig::HostedConfigurationVersion` IS the configuration content hosted for one
    // profile of one application, so every member `CreateHostedConfigurationVersion` declares
    // required — the two ids that address the call, the content it carries and the media type it
    // is carried under — is published "Required: Yes", and the type declares no name
    // CloudFormation could generate.
    RequiredProperties {
        resource_type: crate::state::template::APPCONFIG_HOSTED_CONFIGURATION_VERSION,
        required: &[
            "ApplicationId",
            "ConfigurationProfileId",
            "Content",
            "ContentType",
        ],
    },
    // `AWS::AppConfig::Deployment` IS one rollout of one configuration version into one
    // environment, so every member `StartDeployment` declares required is published
    // "Required: Yes" for it.
    RequiredProperties {
        resource_type: crate::state::template::APPCONFIG_DEPLOYMENT,
        required: &[
            "ApplicationId",
            "ConfigurationProfileId",
            "ConfigurationVersion",
            "DeploymentStrategyId",
            "EnvironmentId",
        ],
    },
    // `AWS::AppConfig::ExperimentRun` IS one run of one experiment definition of one application,
    // so the two members `StartExperimentRun` declares required — the identifiers that address
    // the call — are published "Required: Yes", and the type declares no name CloudFormation
    // could generate.
    RequiredProperties {
        resource_type: crate::state::template::APPCONFIG_EXPERIMENT_RUN,
        required: &["ApplicationIdentifier", "ExperimentDefinitionIdentifier"],
    },
    // `AWS::AppSync::DomainName`: a custom domain IS a name served with a certificate, and
    // `CreateDomainName` declares both members required.
    RequiredProperties {
        resource_type: super::appsync_domain_names::APPSYNC_DOMAIN_NAME,
        required: &["CertificateArn", "DomainName"],
    },
    // `AWS::AppSync::DomainNameApiAssociation` IS the mapping of one API onto one domain, and
    // `AssociateApi` declares both members required.
    RequiredProperties {
        resource_type: super::appsync_domain_names::APPSYNC_DOMAIN_NAME_API_ASSOCIATION,
        required: &["ApiId", "DomainName"],
    },
    // `AWS::Bedrock::RetrievalInstruction` IS the instruction content it carries: a retrieval
    // instruction with no content resolves to nothing at retrieval time, and
    // `CreateRetrievalInstruction` declares `instruction` required beside the `name`
    // CloudFormation generates for a declaration stating none
    // (`smithy_query(query="operation",operation="CreateRetrievalInstruction")`). So a model
    // carrying no `Instruction` describes no retrieval instruction, and the provider refuses it
    // before it asks that service for anything.
    RequiredProperties {
        resource_type: crate::state::template::BEDROCK_RETRIEVAL_INSTRUCTION,
        required: &["Instruction"],
    },
    // The `AWS::NetworkManager::*` types, whose required properties are the members their own
    // create declares required — every one of them the `GlobalNetworkId` of the global network
    // the object lives in, which that call binds as its URI label
    // (`smithy_query(query="operation",operation="CreateSite,CreateDevice,CreateLink,\
    // CreateConnection,AssociateLink,RegisterTransitGateway,AssociateCustomerGateway")`), plus
    // the references and the configuration each of them cannot be made without. (An
    // `AWS::NetworkManager::GlobalNetwork` has none: `CreateGlobalNetwork` declares no member
    // required at all.)
    RequiredProperties {
        resource_type: crate::state::provisioner::network_manager::NETWORKMANAGER_SITE,
        required: &[crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID],
    },
    RequiredProperties {
        resource_type: crate::state::provisioner::network_manager::NETWORKMANAGER_DEVICE,
        required: &[crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID],
    },
    RequiredProperties {
        resource_type: crate::state::provisioner::network_manager::NETWORKMANAGER_LINK,
        required: &[
            "Bandwidth",
            crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID,
            crate::state::provisioner::network_manager::SITE_ID,
        ],
    },
    RequiredProperties {
        resource_type: crate::state::provisioner::network_manager::NETWORKMANAGER_CONNECTION,
        required: &[
            "ConnectedDeviceId",
            crate::state::provisioner::network_manager::DEVICE_ID,
            crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID,
        ],
    },
    RequiredProperties {
        resource_type: crate::state::provisioner::network_manager::NETWORKMANAGER_LINK_ASSOCIATION,
        required: &[
            crate::state::provisioner::network_manager::DEVICE_ID,
            crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID,
            crate::state::provisioner::network_manager::LINK_ID,
        ],
    },
    RequiredProperties {
        resource_type:
            crate::state::provisioner::network_manager::NETWORKMANAGER_TRANSIT_GATEWAY_REGISTRATION,
        required: &[
            crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID,
            crate::state::provisioner::network_manager::TRANSIT_GATEWAY_ARN,
        ],
    },
    RequiredProperties {
        resource_type:
            crate::state::provisioner::network_manager::NETWORKMANAGER_CUSTOMER_GATEWAY_ASSOCIATION,
        required: &[
            crate::state::provisioner::network_manager::CUSTOMER_GATEWAY_ARN,
            crate::state::provisioner::network_manager::DEVICE_ID,
            crate::state::provisioner::network_manager::GLOBAL_NETWORK_ID,
        ],
    },
    // `AWS::Athena::PreparedStatement` IS a statement prepared for the queries of ONE workgroup:
    // the statement's own name, the workgroup it belongs to and the SQL it is prepared from are
    // each published "Required: Yes" and are the members `CreatePreparedStatement` declares
    // required, and neither name is one CloudFormation generates — the pair IS the resource's
    // identity ([`crate::state::template::composite_identity_properties`]), so a declaration
    // missing either half names no statement at all.
    RequiredProperties {
        resource_type: super::athena_resources::ATHENA_PREPARED_STATEMENT,
        required: &["QueryStatement", "StatementName", "WorkGroup"],
    },
    // `AWS::EC2::SpotFleet` IS one Spot Fleet request, so the configuration that request is
    // made from is published "Required: Yes" and is the member `RequestSpotFleet` declares
    // required; the type declares no name CloudFormation could generate.
    RequiredProperties {
        resource_type: crate::state::template::EC2_SPOT_FLEET,
        required: &[super::ec2_spot_fleet::SPOT_FLEET_REQUEST_CONFIG_DATA],
    },
    // `AWS::EFS::AccessPoint` is a view INTO one file system, which `CreateAccessPoint`
    // declares required and the type publishes "Required: Yes"; a MOUNT TARGET is the file
    // system reached from one subnet, and `CreateMountTarget` declares both members required.
    // Neither type declares a name CloudFormation could generate.
    RequiredProperties {
        resource_type: super::efs_resources::EFS_ACCESS_POINT,
        required: &["FileSystemId"],
    },
    RequiredProperties {
        resource_type: super::efs_resources::EFS_MOUNT_TARGET,
        required: &["FileSystemId", "SubnetId"],
    },
    // The four S3 Files types are in the same position, and none of them declares a name
    // CloudFormation could generate: a file system IS a bucket reached through a role, and
    // `CreateFileSystem` declares both members required; an access point is a view INTO one
    // file system; a policy is the document ON one, and `PutFileSystemPolicy` declares the
    // file system and the document required; and a mount target is the file system reached
    // from one subnet, both of which `CreateMountTarget` declares required.
    RequiredProperties {
        resource_type: super::s3files_resources::S3FILES_FILE_SYSTEM,
        required: &["Bucket", "RoleArn"],
    },
    RequiredProperties {
        resource_type: super::s3files_resources::S3FILES_ACCESS_POINT,
        required: &["FileSystemId"],
    },
    RequiredProperties {
        resource_type: super::s3files_resources::S3FILES_FILE_SYSTEM_POLICY,
        required: &["FileSystemId", "Policy"],
    },
    RequiredProperties {
        resource_type: super::s3files_resources::S3FILES_MOUNT_TARGET,
        required: &["FileSystemId", "SubnetId"],
    },
    // `AWS::Glue::TableOptimizer`: an optimizer is a resource OF a catalog table, so every
    // member `CreateTableOptimizer` declares required — the catalog, the database and the
    // table that identify it, the type of optimizer it is, and the configuration it runs
    // under — is published "Required: Yes" and the type declares no name CloudFormation could
    // generate.
    RequiredProperties {
        resource_type: crate::state::template::GLUE_TABLE_OPTIMIZER,
        required: &[
            "CatalogId",
            "DatabaseName",
            "TableName",
            "TableOptimizerConfiguration",
            "Type",
        ],
    },
    // `AWS::LakeFormation::DataCellsFilter`: a filter is a resource OF a catalog table, so
    // the four values that address one — the catalog, the database, the table and the
    // filter's own name — are each published "Required: Yes" and are the members
    // `GetDataCellsFilter` and `DeleteDataCellsFilter` declare required, and the type
    // declares no name CloudFormation could generate. Its `RowFilter` is NOT one of them:
    // the type publishes it "Required: No", so a declaration that omits it reaches Lake
    // Formation and is refused by that service's own validation of the filter.
    RequiredProperties {
        resource_type: crate::state::provisioner::lake_formation_data_cells_filters::LAKEFORMATION_DATA_CELLS_FILTER,
        required: crate::state::provisioner::lake_formation_data_cells_filters::DATA_CELLS_FILTER_ADDRESS,
    },
    // `AWS::FIS::TargetAccountConfiguration`: a configuration is a resource OF an experiment
    // template for ONE account, so the template and the account that address it and the role
    // AWS FIS assumes in that account are each published "Required: Yes" and are the members
    // `CreateTargetAccountConfiguration` declares required, and the type declares no name
    // CloudFormation could generate. Its `Description` is not one of them: the type publishes
    // it "Required: No", so a declaration that omits it reaches FIS and creates a
    // configuration with none.
    RequiredProperties {
        resource_type: crate::state::provisioner::fis_target_account_configurations::FIS_TARGET_ACCOUNT_CONFIGURATION,
        required: crate::state::provisioner::fis_target_account_configurations::TARGET_ACCOUNT_CONFIGURATION_REQUIRED,
    },
    // `AWS::IoT::Authorizer`: the authorizer IS the function that authorizes, so
    // `AuthorizerFunctionArn` is published "Required: Yes" and is the member
    // `CreateAuthorizer` declares required beside the name.
    RequiredProperties {
        resource_type: "AWS::IoT::Authorizer",
        required: &["AuthorizerFunctionArn"],
    },
    // `AWS::IoT::ProvisioningTemplate`: the template IS the body that describes what is
    // provisioned, provisioned AS a role, so both are published "Required: Yes" and both are
    // members `CreateProvisioningTemplate` declares required beside the name.
    RequiredProperties {
        resource_type: super::iot_provisioning_resources::IOT_PROVISIONING_TEMPLATE,
        required: &["ProvisioningRoleArn", "TemplateBody"],
    },
    // `AWS::IoT::RoleAlias`: an alias IS a name for a role, so `RoleArn` is published
    // "Required: Yes" and is the member `CreateRoleAlias` declares required beside the alias.
    RequiredProperties {
        resource_type: super::iot_provisioning_resources::IOT_ROLE_ALIAS,
        required: &["RoleArn"],
    },
    // `AWS::Lambda::Function`: the deployment package is the function, and `CreateFunction`
    // declares `Code` required.
    RequiredProperties {
        resource_type: "AWS::Lambda::Function",
        required: &["Code"],
    },
    // The two Amazon CloudWatch Logs filters a stack declares exist ON a log group, which
    // `PutMetricFilter` and `PutSubscriptionFilter` each declare required and both types
    // publish "Required: Yes". (A metric filter's `FilterPattern` is required of it too, and
    // is judged by the PRE-DEPLOYMENT stage instead — which stage judges a type's missing
    // property is a fact of that type
    // ([`crate::state::property_validation::REQUIRED_PROPERTIES`]).)
    RequiredProperties {
        resource_type: crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER,
        required: &["LogGroupName"],
    },
    RequiredProperties {
        resource_type: "AWS::Logs::SubscriptionFilter",
        required: &["LogGroupName"],
    },
    // The two AWS Elemental MediaConvert types whose SETTINGS are the resource:
    // `CreateJobTemplate` and `CreatePreset` each declare `Settings` required, which both types
    // publish as `SettingsJson` with "Required: Yes" — a template or a preset describes no
    // transcode at all without it.
    RequiredProperties {
        resource_type: crate::state::template::MEDIACONVERT_JOB_TEMPLATE,
        required: &["SettingsJson"],
    },
    RequiredProperties {
        resource_type: crate::state::template::MEDIACONVERT_PRESET,
        required: &["SettingsJson"],
    },
    // The two MEMBERS of a SageMaker AI Studio domain are each created IN one, under a name of
    // their own: `CreateUserProfile` and `CreateSpace` each declare the `DomainId` and the
    // member's own name required, both types publish them "Required: Yes", and neither name is
    // one CloudFormation generates — the pair IS the resource's identity
    // ([`crate::state::template::composite_identity_properties`]), so a declaration missing
    // either half names no resource at all. The DOMAIN's own are the four its type publishes
    // "Required: Yes" beside the name CloudFormation generates for a declaration that states
    // none: the mode its members authenticate with, the settings a user profile of it is
    // created with, and the VPC and the subnets its traffic goes through — the last two being
    // required of the TYPE even though that service's own model leaves them optional for a
    // domain created from Amazon SageMaker Unified Studio.
    RequiredProperties {
        resource_type: super::sagemaker_studio::SAGEMAKER_DOMAIN,
        required: &["AuthMode", "DefaultUserSettings", "SubnetIds", "VpcId"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_studio::SAGEMAKER_USER_PROFILE,
        required: &["DomainId", "UserProfileName"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_studio::SAGEMAKER_SPACE,
        required: &["DomainId", "SpaceName"],
    },
    // The SageMaker AI entities beside that estate, each required of the TYPE exactly where its
    // own create declares the member required beside the name CloudFormation decides
    // (`smithy_query(query="operation",operation="CreateAction,CreateArtifact,CreateContext,\
    // CreateAlgorithm,CreateHub,CreateModelCard,CreateStudioLifecycleConfig,\
    // CreateCodeRepository,CreateFeatureGroup")`): a lineage entity IS what its source and its
    // type say it is, an algorithm IS its training specification, a hub carries the description
    // that service requires of one, a model card IS its content under a status, a Studio
    // lifecycle configuration IS the script it runs and the app type it runs for, a code
    // repository IS the Git configuration it clones, and a feature group IS its feature
    // definitions under the record identifier and the event time that address a record. (An
    // experiment, a trial component and an AI workload configuration each require nothing beyond
    // the name, so neither has a row here.)
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_ACTION,
        required: &["ActionType", "Source"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_ARTIFACT,
        required: &["ArtifactType", "Source"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_CONTEXT,
        required: &["ContextType", "Source"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_ALGORITHM,
        required: &["TrainingSpecification"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_HUB,
        required: &["HubDescription"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_MODEL_CARD,
        required: &["Content", "ModelCardStatus"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_STUDIO_LIFECYCLE_CONFIG,
        required: &[
            "StudioLifecycleConfigAppType",
            "StudioLifecycleConfigContent",
        ],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_CODE_REPOSITORY,
        required: &["GitConfig"],
    },
    RequiredProperties {
        resource_type: super::sagemaker_ai_entities::SAGEMAKER_FEATURE_GROUP,
        required: &[
            "EventTimeFeatureName",
            "FeatureDefinitions",
            "RecordIdentifierFeatureName",
        ],
    },
    // The custom IMAGE of that same control plane: `CreateImage` declares the image's name and
    // the role it is built under required, and the type publishes both "Required: Yes" — an
    // image is built AS a role, so a declaration naming none describes no image that service
    // could build.
    RequiredProperties {
        resource_type: super::sagemaker_image::SAGEMAKER_IMAGE,
        required: &["ImageName", "ImageRoleArn"],
    },
    // `AWS::SecretsManager::ResourcePolicy` IS a policy ON a secret: `PutResourcePolicy`
    // declares both the document and the secret required, and the type publishes both
    // "Required: Yes".
    RequiredProperties {
        resource_type: "AWS::SecretsManager::ResourcePolicy",
        required: &["ResourcePolicy", "SecretId"],
    },
    // `AWS::SecretsManager::RotationSchedule` is the rotation OF a secret, which `RotateSecret`
    // addresses by `SecretId`.
    RequiredProperties {
        resource_type: "AWS::SecretsManager::RotationSchedule",
        required: &["SecretId"],
    },
    // `AWS::StepFunctions::StateMachine`: a state machine runs its executions AS a role, so
    // `RoleArn` is published "Required: Yes" and is the member `CreateStateMachine` declares
    // required beside the definition and the name.
    RequiredProperties {
        resource_type: "AWS::StepFunctions::StateMachine",
        required: &["RoleArn"],
    },
    // The six Amazon GameLift Servers game-hosting types, each carrying the members its own
    // create declares `@required`
    // (`smithy_query(query="operation",operation="CreateAlias,CreateLocation,CreateFleet,\
    // CreateGameSessionQueue,CreateMatchmakingRuleSet,CreateMatchmakingConfiguration")`),
    // which is what each type's reference publishes "Required: Yes" for it. None of the six
    // names is one CloudFormation generates: an alias's and a fleet's `Name` is a descriptive
    // label its create cannot be built without, and the other four names ARE the resource —
    // the handle every call of that service on one takes — so a generated
    // `<stack>-<logical id>-<unique id>` would name no resource the declaration asked for.
    RequiredProperties {
        resource_type: crate::state::template::GAMELIFT_ALIAS,
        required: &["Name", "RoutingStrategy"],
    },
    RequiredProperties {
        resource_type: crate::state::template::GAMELIFT_LOCATION,
        required: &["LocationName"],
    },
    RequiredProperties {
        resource_type: crate::state::template::GAMELIFT_FLEET,
        required: &["Name"],
    },
    RequiredProperties {
        resource_type: crate::state::template::GAMELIFT_GAME_SESSION_QUEUE,
        required: &["Name"],
    },
    RequiredProperties {
        resource_type: crate::state::template::GAMELIFT_MATCHMAKING_RULE_SET,
        required: &["Name", "RuleSetBody"],
    },
    RequiredProperties {
        resource_type: crate::state::template::GAMELIFT_MATCHMAKING_CONFIGURATION,
        required: &[
            "AcceptanceRequired",
            "Name",
            "RequestTimeoutSeconds",
            "RuleSetName",
        ],
    },
];

/// One property whose type's schema states it as a CHOICE between mutually exclusive FORMS:
/// the `oneOf` of subschemas a value of that property has to satisfy exactly one of.
///
/// Not to be confused with [`crate::state::property_validation::ExclusiveProperties`], which is
/// the PRE-DEPLOYMENT stage's reading of a `oneOf` over SEVERAL top-level properties of which
/// at most one may be declared: there the failure is that MORE than one matched, here that NONE
/// of one property's own forms did.
#[derive(Debug, Clone, Copy)]
pub(super) struct OneOfProperty {
    /// The resource type, as a template declares it.
    pub(super) resource_type: &'static str,
    /// The property whose schema states that choice.
    pub(super) property: &'static str,
    /// One entry per subschema, carrying the members that subschema REQUIRES of the property's
    /// own object. A declared value satisfies a subschema when it carries every one of them.
    pub(super) subschemas: &'static [&'static [&'static str]],
}

/// The properties whose value this stage judges against such a choice — see
/// [`one_of_subschemas_unsatisfied`] for the rule, and the module docs for how partial this
/// stage deliberately is.
///
/// `AWS::GameLift::Alias$RoutingStrategy` is the case: an alias routes EITHER to one fleet or
/// to a terminal message, never to neither, and that type's schema states the choice as two
/// subschemas — one requiring the routing type beside the `FleetId` it resolves to, the other
/// requiring it beside the `Message` it displays (`RoutingStrategy$Type`'s own doc: "SIMPLE -
/// The alias resolves to one specific fleet", "TERMINAL - The alias does not resolve to a fleet
/// but instead can be used to display a message to the user", with the message "embedded"). A
/// declared value satisfying neither names no alias that service could make, and the schema
/// validator is what refuses it, so the failure is the PROVIDER's and the resource records it.
///
/// The OWNING service holds the same rule for the strategy an alias may carry at all (its own
/// `validate_routing_strategy`, in
/// `services/service-com-amazonaws-gamelift-gamelift/src/state.rs`); the choice is restated
/// here because nothing of that crate's state is reachable from this one and the two word the
/// refusal differently — the schema validator's sentence here, that service's own there — and
/// each doc names the other so they cannot drift silently.
pub(super) const ONE_OF_PROPERTIES: &[OneOfProperty] = &[OneOfProperty {
    resource_type: crate::state::template::GAMELIFT_ALIAS,
    property: "RoutingStrategy",
    subschemas: &[&["Type", "FleetId"], &["Type", "Message"]],
}];

/// The properties whose value this stage judges against a published set.
///
/// A row is the same shape the PRE-DEPLOYMENT stage's own value catalogue carries
/// ([`crate::state::property_validation::ConstrainedProperty`], whose rows are read here
/// rather than redeclared), and the two lists are deliberately DISJOINT, because a row's
/// stage decides what a client sees: a row THERE fails the stack OPERATION before anything is
/// created (and is turned off by `DisableValidation`), while a row HERE fails the RESOURCE,
/// with the provider's own sentence on its failed event and the stack rolled back. Which stage
/// judges a given property is a fact about the service, so it is read off the recorded
/// behaviour of that type rather than chosen.
///
/// Like [`REQUIRED_PROPERTIES`] above, this is a catalogue grown one row at a time and
/// deliberately PARTIAL: a property no row names is left to the owning service, which is the
/// authority on every value this stage does not judge. A row belongs here where the SET is a
/// fact of the type rather than of one request — the owning API's own enumeration, which the
/// type's schema publishes as that property's `enum` — so that a value outside it can never
/// name a resource the service would make.
pub(super) const ENUMERATED_PROPERTIES: &[ConstrainedProperty] = &[
    // `AWS::Glue::TableOptimizer$Type` is which optimizer of the table the resource is, and
    // AWS Glue enumerates them: `smithy_query(query="shape", shape="TableOptimizerType")` is
    // `compaction | retention | orphan_file_deletion`, which is the set that type's schema
    // publishes for the property. Any other value names no optimizer that service could
    // register, and it is this stage that judges it: a stack declaring one is ADMITTED and the
    // optimizer's own resource is what fails.
    ConstrainedProperty {
        resource_type: crate::state::template::GLUE_TABLE_OPTIMIZER,
        property: "Type",
        admitted: &["compaction", "retention", "orphan_file_deletion"],
    },
];

/// The LOCATION a failure about a property of the type itself is reported at: the root of the
/// document the provider validated, which is the resource's own property document.
const ROOT: &str = "#";

/// The properties whose published value SET its type's schema states as one SUBSCHEMA of a
/// COMPOSITION rather than as a constraint on the property itself.
///
/// The rows are the same shape, and judged by the same [`ConstrainedProperty::admits`], as
/// [`ENUMERATED_PROPERTIES`] above; what differs is only how the schema STATES the set, and so
/// what the validator reports for a value outside it — a composition nothing matched
/// ([`composed_enum_reason`]) rather than one failed keyword. The two catalogues are therefore
/// disjoint in the same way, and which of them a property belongs in is read off the recorded
/// diagnostic of that type rather than chosen.
///
/// `AWS::CodeGuruProfiler::ProfilingGroup$ComputePlatform` is the case: the compute platform a
/// group profiles is one of the two values Amazon CodeGuru Profiler enumerates
/// (`smithy_query(query="shape", shape="ComputePlatform")` is `Default | AWSLambda`), and any
/// other value names no group that service could make. It is THIS stage that judges it: a stack
/// declaring one is ADMITTED and the group's own resource is what fails, with the validator's
/// account of the composition the schema states the set inside.
///
/// The OWNING service holds the same set for the platform a group may carry at all (its own
/// `COMPUTE_PLATFORM_VALUES` check in `CreateProfilingGroup`, in
/// `services/service-com-amazonaws-codeguruprofiler-codeguruprofiler/src/ops/create_profiling_group.rs`);
/// the set is restated here because nothing of that crate's state is reachable from this one and
/// the two word the refusal differently — the schema validator's sentence here, that service's
/// own there — and each doc names the other so they cannot drift silently.
pub(super) const COMPOSED_SET_PROPERTIES: &[ConstrainedProperty] = &[ConstrainedProperty {
    resource_type: crate::state::template::CODEGURUPROFILER_PROFILING_GROUP,
    property: crate::state::provisioner::codeguruprofiler_profiling_groups::COMPUTE_PLATFORM_PROPERTY,
    admitted: &["Default", "AWSLambda"],
}];

/// How many subschemas such a composition is between: the one that gives the value its TYPE and
/// the one that ENUMERATES the values it may be, so a value of the right type that is not one of
/// them matches exactly one of the two.
const COMPOSED_SUBSCHEMAS: usize = 2;

/// One property whose value its type's schema holds between published BOUNDS.
///
/// A row carries the two keywords a JSON schema states a numeric range with, each `None` where
/// the schema states none: the location and the KEYWORD are what the validator's sentence
/// names ([`range_reason`]), so which of the two a value broke is what a client is told.
#[derive(Debug, Clone, Copy)]
pub(super) struct BoundedProperty {
    /// The resource type the property belongs to, as a template declares it.
    pub(super) resource_type: &'static str,
    /// The property's name, as a template spells it.
    pub(super) property: &'static str,
    /// The schema's `minimum`, which is the smallest value the property admits.
    pub(super) minimum: Option<f64>,
    /// The schema's `maximum`, which is the largest.
    pub(super) maximum: Option<f64>,
}

/// The two JSON-schema keywords a numeric range is stated with, which are the names the
/// validator's sentence carries for a value that broke one of them.
const MINIMUM_KEYWORD: &str = "minimum";
const MAXIMUM_KEYWORD: &str = "maximum";

impl BoundedProperty {
    /// The keyword this row's value broke, or `None` for a value inside the bounds.
    ///
    /// The value is read as the NUMBER the schema says the property is, in either spelling a
    /// template gives one — a JSON number, or the quoted scalar a YAML template writes — so a
    /// declaration that states the bound as text is judged by the same rule. A value that is
    /// no number at all breaks a constraint this stage does not judge (the schema's `type`),
    /// so it is left to the owning service, which is the authority on everything here is not.
    fn broken_keyword(&self, declared: &Value) -> Option<&'static str> {
        let value = declared
            .as_f64()
            .or_else(|| declared.as_str().and_then(|text| text.trim().parse().ok()))?;
        if self.minimum.is_some_and(|minimum| value < minimum) {
            return Some(MINIMUM_KEYWORD);
        }
        if self.maximum.is_some_and(|maximum| value > maximum) {
            return Some(MAXIMUM_KEYWORD);
        }
        None
    }
}

/// The properties whose value this stage holds to the bounds its type's schema publishes.
///
/// A catalogue grown one row at a time and deliberately PARTIAL, for the reason the two above
/// are: a property no row names is left to the service that owns the resource. A row belongs
/// here where the RANGE is a fact of the type rather than of one request — the bounds the
/// type's schema publishes for the property, which the owning API documents as that
/// parameter's own range — so a value outside it can never name a resource that service would
/// make.
pub(super) const BOUNDED_PROPERTIES: &[BoundedProperty] = &[
    // `AWS::CloudFront::RealtimeLogConfig$SamplingRate` is the percentage of viewer requests a
    // configuration's log data represents, and CloudFront publishes the range: "You can specify
    // a whole number between 1 and 100 (inclusive)"
    // (`smithy_query(query="doc",shape="CreateRealtimeLogConfigRequest",member="SamplingRate")`),
    // which is the `minimum`/`maximum` pair that type's schema states for the property. A value
    // outside it names no configuration that service could hold, and it is THIS stage that
    // judges it: a stack declaring one is ADMITTED and the configuration's own resource is what
    // fails.
    //
    // The OWNING service reads the same published range for the rate a configuration may carry
    // at all (its own `MIN_SAMPLING_RATE`/`MAX_SAMPLING_RATE` and `realtime_log_config_refusal`,
    // in
    // `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/realtime_log_configs.rs`);
    // the bounds are restated here because nothing of that crate's state is reachable from this
    // one and the two stages word the refusal differently — the schema validator's sentence
    // here, that service's own there — and each doc names the other so they cannot drift
    // silently.
    BoundedProperty {
        resource_type: crate::state::template::CLOUDFRONT_REALTIME_LOG_CONFIG,
        property: "SamplingRate",
        minimum: Some(1.0),
        maximum: Some(100.0),
    },
    // `AWS::KMS::Key$PendingWindowInDays` is the waiting period AWS KMS counts down before it
    // deletes the key, and that service publishes the range of the member the property is carried
    // onto: "This value is optional. If you include a value, it must be between 7 and 30,
    // inclusive"
    // (`smithy_query(query="doc",shape="ScheduleKeyDeletionRequest",member="PendingWindowInDays",
    // model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
    // which is the `minimum`/`maximum` pair that type's schema states for the property. The
    // `@range(min: 1, max: 365)` on the `PendingWindowInDaysType` that member targets is wider,
    // the shape being shared, which is why the documented window is the bound.
    //
    // The property is a member of NO call this type's arm makes to create the key — it travels
    // only on the call that DELETES it — so nothing AWS KMS does could refuse an out-of-range
    // declaration when the key is created: it is THIS stage that judges it, and the key's own
    // resource is what fails, with the schema validator's sentence naming the keyword the number
    // broke. The OWNING service reads the same published window for the value a deletion request
    // may carry at all (its own `ScheduleKeyDeletion` handler, in
    // `services/service-com-amazonaws-kms-trentservice/src/ops/schedule_key_deletion.rs`); the
    // window is restated here because nothing of that crate's state is reachable from this one,
    // and each doc names the other so the two cannot drift silently.
    BoundedProperty {
        resource_type: crate::state::template::KMS_KEY,
        property: "PendingWindowInDays",
        minimum: Some(7.0),
        maximum: Some(30.0),
    },
    // ...and `RotationPeriodInDays`, how long that service leaves between two automatic rotations
    // of the key's material, whose bounds are the ones AWS KMS states on the member it IS passed
    // to: `EnableKeyRotation$RotationPeriodInDays` targets a `RotationPeriodInDaysType` with
    // `@range(min: 90, max: 2560)`
    // (`smithy_query(query="shape",shape="RotationPeriodInDaysType",
    // model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
    // which that type's schema states as the property's `minimum`/`maximum`. A declaration outside
    // them is refused HERE rather than carried to that call, so the key the stack would have been
    // left with is never created.
    BoundedProperty {
        resource_type: crate::state::template::KMS_KEY,
        property: "RotationPeriodInDays",
        minimum: Some(90.0),
        maximum: Some(2560.0),
    },
    // The six numeric properties of `AWS::Lambda::EventSourceMapping`, whose schema states each
    // one's `minimum`/`maximum` as the `@range` AWS Lambda publishes on the member the property is
    // carried onto (`smithy_query(query="operation",operation="CreateEventSourceMapping",
    // model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/\
    // com-amazonaws-lambda-awsgirapiservice.json")`: `BatchSize` `@range(min: 1, max: 10000)`,
    // `MaximumBatchingWindowInSeconds` `@range(min: 0, max: 300)`, `MaximumRecordAgeInSeconds`
    // `@range(min: -1, max: 604800)`, `MaximumRetryAttempts` `@range(min: -1, max: 10000)`,
    // `ParallelizationFactor` `@range(min: 1, max: 10)` and `TumblingWindowInSeconds`
    // `@range(min: 0, max: 900)`).
    //
    // The range is a fact of the TYPE, so a declaration outside it names no mapping that service
    // could ever hold, and it is THIS stage that judges it: the trigger's own resource fails with
    // the schema validator's sentence naming the keyword the number broke, before
    // `CreateEventSourceMapping` is called at all, so what a client reads back points at the
    // offending template property rather than attributing the refusal to the owning API.
    //
    // The OWNING service holds the same ranges for the value its call may carry at all — they are
    // the `@range` its model states on each member, enforced before its handler is reached — so
    // the bounds are restated here rather than read from there: the two stages word the refusal
    // differently (the schema validator's sentence here, that API's own parameter refusal there),
    // and a value this stage admits is still judged there.
    //
    // The members the type nests inside a structure (a scaling configuration's concurrency, a
    // provisioned poller's counts) state bounds of their own, which the validator reports at the
    // pointer of the NESTED member; this stage reads the document's root, so they are left to the
    // owning service as the rest of its partiality is.
    BoundedProperty {
        resource_type: super::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING,
        property: "BatchSize",
        minimum: Some(1.0),
        maximum: Some(10_000.0),
    },
    BoundedProperty {
        resource_type: super::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING,
        property: "MaximumBatchingWindowInSeconds",
        minimum: Some(0.0),
        maximum: Some(300.0),
    },
    BoundedProperty {
        resource_type: super::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING,
        property: "MaximumRecordAgeInSeconds",
        minimum: Some(-1.0),
        maximum: Some(604_800.0),
    },
    BoundedProperty {
        resource_type: super::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING,
        property: "MaximumRetryAttempts",
        minimum: Some(-1.0),
        maximum: Some(10_000.0),
    },
    BoundedProperty {
        resource_type: super::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING,
        property: "ParallelizationFactor",
        minimum: Some(1.0),
        maximum: Some(10.0),
    },
    BoundedProperty {
        resource_type: super::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING,
        property: "TumblingWindowInSeconds",
        minimum: Some(0.0),
        maximum: Some(900.0),
    },
    // `AWS::EC2::PrefixList$MaxEntries` is "the maximum number of entries for the prefix list",
    // and the type's schema states its lower bound as the `minimum` keyword: a prefix list holds
    // at least one entry, so a declaration asking for fewer names no list Amazon EC2 could ever
    // hold. The member carries no range in that service's own model at all
    // (`smithy_query(query="operation",operation="CreateManagedPrefixList",
    // model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/\
    // com-amazonaws-ec2-amazonec2.json")` declares it a required `Integer` with no `@range` and
    // the operation no modelled errors), so the bound is the TYPE's, which is what makes it this
    // stage's: the list's own resource fails with the schema validator's sentence naming the
    // keyword the number broke, before `CreateManagedPrefixList` is called at all, rather than
    // carrying that service's parameter refusal.
    //
    // No `maximum`: the schema states none, the most entries a list may hold being an account
    // quota rather than a fact of the type.
    BoundedProperty {
        resource_type: super::ec2_network_plumbing::EC2_PREFIX_LIST,
        property: "MaxEntries",
        minimum: Some(1.0),
        maximum: None,
    },
];

/// One property whose admitted TEXT its type's schema states: the LENGTH a value is held
/// between and the SPELLING it has to be in.
///
/// A row carries the three keywords a JSON schema states those with, each `None` where the
/// schema states none: the location and the KEYWORD are what the validator names for every one
/// of them ([`keyword_clause`]), and a value that breaks SEVERAL is reported with one clause
/// each ([`text_reason`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct TextProperty {
    /// The resource type the property belongs to, as a template declares it.
    pub(super) resource_type: &'static str,
    /// The POINTER from the property document's root down to the instance the constraint is
    /// about, as a template spells each segment: one segment for a property of the type itself,
    /// and one per member for a value nested inside a structure it declares.
    ///
    /// Where the instance it reaches is a LIST, the constraint is the schema's on that list's
    /// ITEMS, and each item is judged at its own pointer beneath this one
    /// ([`Self::broken_clauses`]).
    pub(super) path: &'static [&'static str],
    /// The schema's `minLength`, the fewest characters the property admits.
    pub(super) min_length: Option<usize>,
    /// The schema's `maxLength`, the most it admits.
    pub(super) max_length: Option<usize>,
    /// The schema's `pattern`, the expression a value has to match, in the schema's own
    /// spelling.
    pub(super) pattern: Option<&'static str>,
}

/// The three JSON-schema keywords a text constraint is stated with, which are the names the
/// validator's sentence carries for a value that broke one of them.
const MIN_LENGTH_KEYWORD: &str = "minLength";
const MAX_LENGTH_KEYWORD: &str = "maxLength";
const PATTERN_KEYWORD: &str = "pattern";

impl TextProperty {
    /// Every clause the validator words about this row's value, in the order it checks the
    /// keywords — the LENGTH bounds and then the SPELLING — and EMPTY for a value the row
    /// admits.
    ///
    /// A value can break more than one of them at once, and the validator reports each clause it
    /// found rather than the first: a name too short to be a name at all can be outside the
    /// spelling as well, and what a client reads is both.
    ///
    /// A value that is no TEXT at all breaks a constraint this stage does not judge (the
    /// schema's `type`), so it is left to the owning service, which is the authority on
    /// everything here is not — and so is an expression no engine of this tree reads, which
    /// admits every value ([`::service_common::unapplied_patterns::modelled_pattern_admits`],
    /// the one evaluation of a published expression this tree holds).
    /// A LIST is the schema's constraint on its ITEMS, so the FIRST item outside what the row
    /// admits is the one reported — as the first PROPERTY outside its row's constraints is
    /// ([`text_outside_published_constraints`]) — and its clauses name the item's own pointer,
    /// the index included, which is what tells a client WHICH entry of a declared list the
    /// validator refused.
    fn broken_clauses(&self, declared: &Value) -> Vec<String> {
        if let Value::Array(items) = declared {
            return items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    self.clauses_at(&format!("{}/{index}", self.location()), item)
                })
                .find(|clauses| !clauses.is_empty())
                .unwrap_or_default();
        }
        self.clauses_at(&self.location(), declared)
    }

    /// The pointer body of the instance this row constrains: the path's segments joined as a JSON
    /// pointer writes them ([`keyword_clause`] puts the document's root in front).
    fn location(&self) -> String {
        self.path.join("/")
    }

    /// Every clause the validator words about ONE instance, at the pointer `location`.
    fn clauses_at(&self, location: &str, declared: &Value) -> Vec<String> {
        let Some(value) = declared.as_str() else {
            return Vec::new();
        };
        // CHARACTERS, which is what a JSON schema's length keywords count.
        let length = value.chars().count();
        let mut clauses = Vec::new();
        if self.min_length.is_some_and(|minimum| length < minimum) {
            clauses.push(keyword_clause(location, MIN_LENGTH_KEYWORD));
        }
        if self.max_length.is_some_and(|maximum| length > maximum) {
            clauses.push(keyword_clause(location, MAX_LENGTH_KEYWORD));
        }
        let outside_the_spelling = self.pattern.is_some_and(|pattern| {
            !::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
        });
        if outside_the_spelling {
            clauses.push(keyword_clause(location, PATTERN_KEYWORD));
        }
        clauses
    }
}

/// The spelling an Amazon ECR repository name is admitted in, which the type's registry schema
/// states as the property's `pattern` and the owning API publishes as the same expression on the
/// member the property is passed to (`smithy_query(query="operation",
/// operation="CreateRepository")` — `repositoryName`, `@length(min: 2, max: 256)` and this
/// `@pattern`).
const ECR_REPOSITORY_NAME_PATTERN: &str =
    r"^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$";

/// The properties whose value this stage holds to the LENGTH and the SPELLING its type's schema
/// publishes.
///
/// A catalogue grown one row at a time and deliberately PARTIAL, for the reason the three above
/// are: a property no row names is left to the service that owns the resource. A row belongs
/// here where the length and the spelling are facts of the TYPE rather than of one request — the
/// `MinLength`/`MaxLength`/`Pattern` the type's schema publishes for the property, which the
/// owning API publishes as the same constraints on the member the property is passed to — so a
/// value outside them can never name a resource that service would make.
pub(super) const TEXT_PROPERTIES: &[TextProperty] = &[
    // `AWS::ECR::Repository$RepositoryName` is the name the private registry's repository is
    // created under, and the bounds its schema states are the ones Amazon ECR publishes for the
    // member it is passed to ([`ECR_REPOSITORY_NAME_PATTERN`]). A name outside them names no
    // repository that registry could hold, and it is THIS stage that judges it: a stack
    // declaring one is ADMITTED and the repository's own resource is what fails, with the
    // schema validator's sentence naming the keyword the name broke rather than the owning
    // API's own parameter refusal.
    TextProperty {
        resource_type: crate::state::template::ECR_REPOSITORY,
        path: &["RepositoryName"],
        min_length: Some(2),
        max_length: Some(256),
        pattern: Some(ECR_REPOSITORY_NAME_PATTERN),
    },
    // `AWS::Lambda::CodeSigningConfig$AllowedPublishers.SigningProfileVersionArns` is the set of
    // signing profile VERSIONS the configuration trusts a package signed by, and the schema
    // constrains each ITEM of that list to the ARN spelling
    // ([`SIGNING_PROFILE_VERSION_ARN_PATTERN`]) and length AWS Lambda publishes for the member it
    // is passed to. A value outside them names no signing profile version that service could
    // ever resolve — so the configuration would enforce its policy against a publisher that
    // cannot exist — and it is THIS stage that judges it: the stack is admitted and the
    // configuration's own resource is what fails, with the schema validator's sentence naming the
    // keyword the item broke at the item's own pointer.
    TextProperty {
        resource_type: crate::state::provisioning::code_signing::LAMBDA_CODE_SIGNING_CONFIG,
        path: &[
            crate::state::provisioning::code_signing::ALLOWED_PUBLISHERS_PROPERTY,
            crate::state::provisioning::code_signing::SIGNING_PROFILE_VERSION_ARNS_MEMBER,
        ],
        min_length: None,
        max_length: Some(10_000),
        pattern: Some(SIGNING_PROFILE_VERSION_ARN_PATTERN),
    },
];

/// The spelling a signing profile version ARN is admitted in, which the type's schema states as
/// the item `pattern` of its publisher list and AWS Lambda publishes as the same expression on the
/// member the property is passed to (`smithy_query(query="shape",
/// shape="SigningProfileVersionArns")` — the list's member targets `Arn`, `@length(min: 0, max:
/// 10000)` with this `@pattern`).
const SIGNING_PROFILE_VERSION_ARN_PATTERN: &str =
    r"^arn:(aws[a-zA-Z0-9-]*):([a-zA-Z0-9\-])+:((eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1})?:(\d{12})?:(.*)$";

/// The error code a model-validation failure carries: the provider refused the REQUEST it was
/// handed, which is the class CloudFormation reports such a failure under
/// (`HandlerErrorCode: InvalidRequest`, per [`super::handler_error_code`]).
const MODEL_VALIDATION_CODE: &str = "InvalidRequest";

/// `Some(refusal)` where the property document `properties` of a resource of `resource_type`
/// does not carry a property this stage judges required ([`REQUIRED_PROPERTIES`]) — the first
/// such property in the order the type's reference publishes them — or carries one whose value
/// is outside the set its schema publishes ([`ENUMERATED_PROPERTIES`]); `None` for a type with
/// no row and for a document this stage finds nothing wrong with.
///
/// PRESENCE is judged before VALUE, because a property that is not there has no value to
/// judge.
///
/// A document that is not an object at all (a declaration with no `Properties` member) carries
/// no property, so it is reported for the first one its row names.
pub(super) fn refusal(resource_type: &str, properties: &Value) -> Option<Refusal> {
    if let Some(property) = declared_read_only_property(resource_type, properties) {
        return Some(Refusal {
            code: MODEL_VALIDATION_CODE.to_string(),
            message: read_only_reason(resource_type, property),
        });
    }
    if let Some(missing) = missing_required_property(resource_type, properties) {
        return Some(Refusal {
            code: MODEL_VALIDATION_CODE.to_string(),
            message: reason(missing),
        });
    }
    if let Some((property, subschemas)) = one_of_subschemas_unsatisfied(resource_type, properties)
    {
        return Some(Refusal {
            code: MODEL_VALIDATION_CODE.to_string(),
            message: one_of_reason(property, subschemas),
        });
    }
    if let Some((property, keyword)) = property_outside_published_bounds(resource_type, properties)
    {
        return Some(Refusal {
            code: MODEL_VALIDATION_CODE.to_string(),
            message: range_reason(property, keyword),
        });
    }
    if let Some(clauses) = text_outside_published_constraints(resource_type, properties) {
        return Some(Refusal {
            code: MODEL_VALIDATION_CODE.to_string(),
            message: text_reason(&clauses),
        });
    }
    if let Some(property) = property_outside_composed_set(resource_type, properties) {
        return Some(Refusal {
            code: MODEL_VALIDATION_CODE.to_string(),
            message: composed_enum_reason(property),
        });
    }
    let outside = property_outside_published_set(resource_type, properties)?;
    Some(Refusal {
        code: MODEL_VALIDATION_CODE.to_string(),
        message: enum_reason(outside),
    })
}

/// The first property of `resource_type` whose declared value is outside the bounds its schema
/// publishes for it ([`BOUNDED_PROPERTIES`]), with the KEYWORD that value broke; `None` where
/// every such property the document carries states a value inside its bounds, and for a
/// property the document does not carry at all.
fn property_outside_published_bounds(
    resource_type: &str,
    properties: &Value,
) -> Option<(&'static str, &'static str)> {
    BOUNDED_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource_type)
        .find_map(|row| {
            properties
                .get(row.property)
                .and_then(|declared| row.broken_keyword(declared))
                .map(|keyword| (row.property, keyword))
        })
}

/// Every clause the validator words about the first property of `resource_type` whose declared
/// value is outside the LENGTH or the SPELLING its schema publishes for it ([`TEXT_PROPERTIES`]);
/// `None` where every such property the document carries states a value the row admits, and for a
/// property the document does not carry at all.
fn text_outside_published_constraints(
    resource_type: &str,
    properties: &Value,
) -> Option<Vec<String>> {
    TEXT_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource_type)
        .map(|row| {
            declared_at(properties, row.path)
                .map(|declared| row.broken_clauses(declared))
                .unwrap_or_default()
        })
        .find(|clauses| !clauses.is_empty())
}

/// The instance one row's pointer reaches in the validated document, or `None` where the document
/// carries nothing at that path — a value that is not there is the required-property question
/// above, not this one.
fn declared_at<'a>(properties: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut reached = properties;
    for segment in path {
        reached = reached.get(segment)?;
    }
    Some(reached)
}

/// The first property of `resource_type` whose declared value is outside the set its schema
/// publishes for it ([`ENUMERATED_PROPERTIES`]); `None` where every such property the document
/// carries states one of those values, and for a property the document does not carry at all —
/// a value that is not there is the required-property question above, not this one.
///
/// Membership is the rows' own [`ConstrainedProperty::admits`], the one reading of a published
/// value set in this crate, so this stage and the pre-deployment one cannot drift apart about
/// which values a property has.
fn property_outside_published_set(
    resource_type: &str,
    properties: &Value,
) -> Option<&'static str> {
    first_property_outside(ENUMERATED_PROPERTIES, resource_type, properties)
}

/// The same question of the properties whose set its schema states as one subschema of a
/// COMPOSITION ([`COMPOSED_SET_PROPERTIES`]): the membership rule is the one above, only the
/// diagnostic differs.
fn property_outside_composed_set(
    resource_type: &str,
    properties: &Value,
) -> Option<&'static str> {
    first_property_outside(COMPOSED_SET_PROPERTIES, resource_type, properties)
}

/// The first row of `catalogue` for `resource_type` whose property the document carries with a
/// value the row does not admit — the ONE reading of a published value set in this stage, so the
/// two catalogues above cannot come to judge membership differently.
fn first_property_outside(
    catalogue: &'static [ConstrainedProperty],
    resource_type: &str,
    properties: &Value,
) -> Option<&'static str> {
    catalogue
        .iter()
        .filter(|row| row.resource_type == resource_type)
        .find(|row| {
            properties
                .get(row.property)
                .is_some_and(|declared| !row.admits(declared))
        })
        .map(|row| row.property)
}

/// The first property of `resource_type` this stage judges required that `properties` does not
/// carry.
fn missing_required_property(resource_type: &str, properties: &Value) -> Option<&'static str> {
    REQUIRED_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource_type)
        .find_map(|row| {
            row.required
                .iter()
                .find(|property| properties.get(*property).is_none())
                .copied()
        })
}

/// How a resource provider's model validation reports a property its type's schema marks
/// required that the declaration does not carry: the schema validator's own sentence, around
/// the location in the validated document the failure is about and the member that is missing.
pub(super) fn reason(member: &str) -> String {
    format!("Model validation failed ({ROOT}: required key [{member}] not found)")
}

/// The read-only property of `resource_type` the document `properties` states that the type's
/// own handler REFUSES a declaration for
/// ([`crate::state::template::REFUSED_READ_ONLY_PROPERTIES`]) — the first such property in the
/// order that row names them; `None` for a type with no such property and for a document that
/// states none of them.
///
/// A document that is not an object at all states no property, so it states none of these.
fn declared_read_only_property(
    resource_type: &str,
    properties: &Value,
) -> Option<&'static str> {
    let document = properties.as_object()?;
    crate::state::template::refused_read_only_properties(resource_type)
        .iter()
        .find(|property| document.contains_key(**property))
        .copied()
}

/// How a type's handler reports a READ-ONLY property the declaration it was handed states: the
/// handler's own sentence, whose one variable part is the property the template carried.
///
/// It is the HANDLER's wording rather than the schema validator's — the handler checked the
/// model itself rather than running it through the validator — so the text carries no document
/// location, and CloudFormation quotes it in the envelope every handler refusal is quoted in
/// ([`super::handler_failure_reason`]), under the class a refused REQUEST falls in. WHICH of
/// the forms a handler states it in is a fact of that handler, recorded beside the properties
/// it refuses ([`crate::state::template::ReadOnlyWording`]).
pub(super) fn read_only_reason(resource_type: &str, property: &str) -> String {
    match crate::state::template::read_only_refusal_wording(resource_type) {
        crate::state::template::ReadOnlyWording::Sentence => {
            format!("{property} is a read-only property.")
        }
        crate::state::template::ReadOnlyWording::Clause => {
            format!("{property} is a read only property")
        }
        crate::state::template::ReadOnlyWording::Capitalised => {
            format!("{property} is a Read-Only property")
        }
    }
}

/// The first property of `resource_type` whose declared value satisfies NONE of the subschemas
/// its type's schema states as a choice between them ([`ONE_OF_PROPERTIES`]), with HOW MANY
/// subschemas that choice is between; `None` where every such property the document carries
/// satisfies one of them, and for a property the document does not carry at all — a value that
/// is not there is the required-property question above, not this one.
///
/// A subschema is satisfied when the declared value carries every member that subschema
/// requires: the choice is between FORMS of the property, and which form a value is in is what
/// members it states.
fn one_of_subschemas_unsatisfied(
    resource_type: &str,
    properties: &Value,
) -> Option<(&'static str, usize)> {
    ONE_OF_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource_type)
        .find(|row| {
            properties.get(row.property).is_some_and(|declared| {
                !row.subschemas.iter().any(|required| {
                    required
                        .iter()
                        .all(|member| declared.get(member).is_some_and(|value| !value.is_null()))
                })
            })
        })
        .map(|row| (row.property, row.subschemas.len()))
}

/// How a resource provider's model validation reports a property whose declared value is in
/// none of the forms its type's schema states as a choice between them: the schema validator's
/// own account of a `oneOf` nothing matched, at the LOCATION of that property in the validated
/// document, naming how many subschemas the choice was between.
///
/// Its fixed text is the validator's — the two lines it reports such a failure as, the second
/// repeating the location the choice was stated at — and its variable parts are the property's
/// pointer and that count.
pub(super) fn one_of_reason(property: &str, subschemas: usize) -> String {
    composition_diagnostic(
        property,
        subschemas,
        &format!(
            "{ROOT}/{property}: {ROOT}: no subschema matched out of the total {subschemas} \
             subschemas"
        ),
    )
}

/// How it reports a property whose declared value is outside a published value SET its type's
/// schema states as one subschema of a COMPOSITION ([`COMPOSED_SET_PROPERTIES`]): the same
/// account of a composition the value matched only one subschema of, with the failed `enum`
/// keyword as the cause under it.
pub(super) fn composed_enum_reason(property: &str) -> String {
    composition_diagnostic(
        property,
        COMPOSED_SUBSCHEMAS,
        &keyword_clause(property, ENUM_KEYWORD),
    )
}

/// The validator's own envelope around a failure about a property its schema states as a
/// COMPOSITION: the SUMMARY of how many of its subschemas the value matched, in the parentheses
/// every such diagnostic opens with, and then the one CAUSE under it on a line of its own,
/// followed by the location that cause was raised at.
///
/// The ONE wording of that envelope in this stage, so the two compositions above — a choice
/// between forms of the property and a choice between its type and its published set — cannot
/// come to word the same failure differently.
fn composition_diagnostic(property: &str, subschemas: usize, cause: &str) -> String {
    format!(
        "Model validation failed ({ROOT}/{property}: {ROOT}: only 1 subschema matches out of \
         {subschemas})\n{cause} ({ROOT}/{property})"
    )
}

/// How a resource provider's model validation reports a property whose declared value breaks
/// ONE of the constraints its type's schema states for it: the schema validator's own sentence,
/// around the LOCATION of that property in the validated document and the NAME of the schema
/// keyword that failed — the same sentence shape as [`reason`], whose fixed text is the
/// validator's.
///
/// The ONE wording of that sentence in this stage, so the value questions below — a value
/// outside a published set, outside a numeric range, and outside a published length or spelling
/// — cannot come to word the same failure differently. The validator names the constraint it
/// checked rather than the value it was given, which is why nothing of the declaration reaches
/// it beyond the property's own name.
pub(super) fn constraint_reason(property: &str, keyword: &str) -> String {
    diagnostic(&[keyword_clause(property, keyword)])
}

/// ONE clause of such a diagnostic: the location of the instance the constraint is about —
/// its JSON pointer under the document's root, which for a property of the type itself is that
/// property's own name — and the keyword its value failed.
fn keyword_clause(location: &str, keyword: &str) -> String {
    format!("{ROOT}/{location}: failed validation constraint for keyword [{keyword}]")
}

/// The validator's own envelope around the clauses of one diagnostic, which it writes one to a
/// line — so a value that broke SEVERAL constraints is reported as the several clauses it is.
fn diagnostic(clauses: &[String]) -> String {
    format!("Model validation failed ({})", clauses.join("\n"))
}

/// How that validation reports a property whose declared value is outside the set its type's
/// schema publishes: [`constraint_reason`] for the keyword a published set is stated with.
pub(super) fn enum_reason(property: &str) -> String {
    constraint_reason(property, ENUM_KEYWORD)
}

/// The keyword a JSON schema states a published value set with, which is the name the
/// validator's sentence carries for a value outside it.
const ENUM_KEYWORD: &str = "enum";

/// How it reports a property whose declared value is outside the bounds its type's schema
/// publishes: the same sentence, around the name of the bound keyword that failed (`minimum` or
/// `maximum`).
pub(super) fn range_reason(property: &str, keyword: &str) -> String {
    constraint_reason(property, keyword)
}

/// The sentence a declared TEXT value's broken constraints are reported in: every clause the
/// validator found, in the envelope it writes them in ([`diagnostic`]).
pub(super) fn text_reason(clauses: &[String]) -> String {
    diagnostic(clauses)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a declaration that does not carry a property this stage judges required is
    /// refused with the validator's sentence naming THAT member, whichever type and property
    /// it is — and one carrying every property its row names is not refused here at all.
    #[test]
    fn a_missing_required_property_is_refused_naming_the_member() {
        let cases: &[(&str, &str, Value, Option<&str>)] = &[
            (
                "a state machine declaring no role",
                "AWS::StepFunctions::StateMachine",
                ::serde_json::json!({"DefinitionString": "{}"}),
                Some("RoleArn"),
            ),
            (
                "a state machine declaring the role it runs as",
                "AWS::StepFunctions::StateMachine",
                ::serde_json::json!({
                    "DefinitionString": "{}",
                    "RoleArn": "arn:aws:iam::000000000000:role/r",
                }),
                None,
            ),
            (
                "a resource policy declaring neither of the two it needs, reported for the \
                 first the reference publishes",
                "AWS::SecretsManager::ResourcePolicy",
                ::serde_json::json!({}),
                Some("ResourcePolicy"),
            ),
            (
                "a resource policy declaring the document but not the secret",
                "AWS::SecretsManager::ResourcePolicy",
                ::serde_json::json!({"ResourcePolicy": {"Version": "2012-10-17"}}),
                Some("SecretId"),
            ),
            (
                "a filter declaring no log group",
                "AWS::Logs::MetricFilter",
                ::serde_json::json!({"FilterPattern": ""}),
                Some("LogGroupName"),
            ),
            (
                "a declaration with no property document at all",
                "AWS::IoT::Authorizer",
                Value::Null,
                Some("AuthorizerFunctionArn"),
            ),
            (
                "a type this stage holds no row for",
                "AWS::SNS::Topic",
                Value::Null,
                None,
            ),
        ];
        for (case, resource_type, properties, missing) in cases {
            let refused = refusal(resource_type, properties);
            assert_eq!(
                refused.as_ref().map(|refusal| refusal.message.clone()),
                missing.map(reason),
                "case {case:?}: expected the failure for {missing:?}, got {refused:?}"
            );
            if let Some(refusal) = refused {
                assert_eq!(
                    refusal.code, MODEL_VALIDATION_CODE,
                    "case {case:?}: expected the request to be the thing refused, got {refusal:?}"
                );
            }
        }
    }

    /// The sentence itself: fixed text around the root of the validated document and the
    /// member, with nothing of the resource or the stack in it.
    #[test]
    fn the_reason_is_the_validators_sentence() {
        assert_eq!(
            reason("RoleArn"),
            "Model validation failed (#: required key [RoleArn] not found)",
            "expected the schema validator's own wording"
        );
        assert_eq!(
            enum_reason("Type"),
            "Model validation failed (#/Type: failed validation constraint for keyword [enum])",
            "expected the schema validator's own wording for the failed constraint"
        );
    }

    /// RULE: a declaration that states a read-only property its type's own handler refuses is
    /// refused by that handler, naming the property the template carried; a read-only property
    /// the handler IGNORES, and every other member, pass this stage.
    ///
    /// The rows span what the rule generalises over: which type the declaration is of, which
    /// read-only property it states, the form of its value, a declaration stating the ignored one
    /// instead, one stating neither, a document that is no object at all, and a type with no such
    /// property. The declarations are the ones the deployment really hands a handler, so the
    /// ignored property is already gone from them
    /// ([`crate::state::template::without_read_only`] does that).
    #[test]
    fn a_read_only_property_the_handler_refuses_fails_the_resource() {
        let queue = crate::state::template::SQS_QUEUE;
        let api_key = crate::state::template::APPSYNC_API_KEY;
        let part = crate::state::template::APIGATEWAY_DOCUMENTATION_PART;
        let gateway_response = crate::state::template::APIGATEWAY_GATEWAY_RESPONSE;
        // (case, resource type, the declaration, the property the handler must name).
        let cases: &[(&str, &str, Value, Option<&str>)] = &[
            (
                "a queue stating the url its service serves it at",
                queue,
                ::serde_json::json!({"QueueName": "q", "QueueUrl": "https://x/000/q"}),
                Some("QueueUrl"),
            ),
            (
                "a queue stating that url as something other than text",
                queue,
                ::serde_json::json!({"QueueUrl": 7}),
                Some("QueueUrl"),
            ),
            (
                "a queue whose declaration states only its own settable attributes",
                queue,
                ::serde_json::json!({"QueueName": "q", "VisibilityTimeout": 30}),
                None,
            ),
            (
                "a queue declaring no property document at all",
                queue,
                Value::Null,
                None,
            ),
            (
                "an api key stating the id AWS AppSync mints for it",
                api_key,
                ::serde_json::json!({
                    "ApiId": "anapiid",
                    "Description": "second",
                    "ApiKeyId": "da2-0123456789abcdefghijkl",
                }),
                Some("ApiKeyId"),
            ),
            (
                "an api key stating that id as something other than text",
                api_key,
                ::serde_json::json!({"ApiId": "anapiid", "ApiKeyId": 7}),
                Some("ApiKeyId"),
            ),
            (
                "a documentation part stating the id API Gateway assigns it",
                part,
                ::serde_json::json!({
                    "RestApiId": "a1b2c3d4e5",
                    "Location": {"Type": "API"},
                    "Properties": "{\"description\":\"the api\"}",
                    "DocumentationPartId": "p9k2m1",
                }),
                Some("DocumentationPartId"),
            ),
            (
                "a documentation part stating that id as something other than text",
                part,
                ::serde_json::json!({"RestApiId": "a1b2c3d4e5", "DocumentationPartId": 7}),
                Some("DocumentationPartId"),
            ),
            (
                "a documentation part stating only what its create takes",
                part,
                ::serde_json::json!({
                    "RestApiId": "a1b2c3d4e5",
                    "Location": {"Type": "API"},
                    "Properties": "{\"description\":\"the api\"}",
                }),
                None,
            ),
            (
                "a gateway response stating the id of the customization itself",
                gateway_response,
                ::serde_json::json!({
                    "RestApiId": "a1b2c3d4e5",
                    "ResponseType": "DEFAULT_4XX",
                    "StatusCode": "404",
                    "Id": "a1b2c3d4e5:DEFAULT_4XX",
                }),
                Some("Id"),
            ),
            (
                "a gateway response stating that id as something other than text",
                gateway_response,
                ::serde_json::json!({"ResponseType": "DEFAULT_5XX", "Id": 7}),
                Some("Id"),
            ),
            (
                "a gateway response stating only what its put takes",
                gateway_response,
                ::serde_json::json!({
                    "RestApiId": "a1b2c3d4e5",
                    "ResponseType": "DEFAULT_4XX",
                    "ResponseTemplates": {"application/json": "{}"},
                }),
                None,
            ),
            (
                "an api key stating only what its create takes",
                api_key,
                ::serde_json::json!({"ApiId": "anapiid", "Description": "first"}),
                None,
            ),
            (
                "a type whose handler refuses no read-only property",
                "AWS::SNS::Topic",
                ::serde_json::json!({"TopicArn": "arn:aws:sns:us-east-1:000000000000:t"}),
                None,
            ),
        ];
        for (case, resource_type, properties, refused_property) in cases {
            let refused = refusal(resource_type, properties);
            assert_eq!(
                refused.as_ref().map(|refusal| refusal.message.clone()),
                refused_property.map(|property| read_only_reason(resource_type, property)),
                "case {case:?}: expected the refusal of {refused_property:?}, got {refused:?}"
            );
            if let Some(refusal) = refused {
                assert_eq!(
                    refusal.code, MODEL_VALIDATION_CODE,
                    "case {case:?}: expected the request to be the thing refused, got {refusal:?}"
                );
            }
        }
        assert_eq!(
            (
                read_only_reason(queue, "QueueUrl"),
                read_only_reason(api_key, "ApiKeyId"),
                read_only_reason(
                    crate::state::template::APIGATEWAY_GATEWAY_RESPONSE,
                    "Id"
                ),
            ),
            (
                "QueueUrl is a read-only property.".to_string(),
                "ApiKeyId is a read-only property.".to_string(),
                "Id is a read only property".to_string(),
            ),
            "expected each handler's own wording for a read-only property"
        );
    }

    /// RULE: a property whose value its type's schema constrains to a published set is refused
    /// for any value outside that set, at the location of THAT property — while every value the
    /// set carries passes this stage.
    ///
    /// The rows span the set itself (each published value), values outside it (a near miss, a
    /// value of a neighbouring enum, the wrong case, the empty string), a value that is not a
    /// string at all, a property the declaration leaves out (which is the required-property
    /// question, not this one) and a type this stage holds no enumerated row for.
    #[test]
    fn a_value_outside_the_published_set_is_refused_naming_that_property() {
        let optimizer = crate::state::template::GLUE_TABLE_OPTIMIZER;
        /// The members the Glue optimizer rows carry beside the one under test, so the
        /// required-property stage passes and the VALUE is what each row judges.
        fn declared(optimizer_type: Value) -> Value {
            ::serde_json::json!({
                "CatalogId": "000000000000",
                "DatabaseName": "lake",
                "TableName": "orders",
                "TableOptimizerConfiguration": {"RoleArn": "arn", "Enabled": true},
                "Type": optimizer_type,
            })
        }
        let mut cases: Vec<(String, &str, Value, Option<&str>)> = Vec::new();
        // Every value the published set carries passes, including the two the issue did not
        // cite.
        for published in ["compaction", "retention", "orphan_file_deletion"] {
            cases.push((
                format!("the published value {published:?}"),
                optimizer,
                declared(Value::String(published.to_string())),
                None,
            ));
        }
        for outside in [
            "compact",
            "COMPACTION",
            "Compaction",
            "snapshot_retention",
            "",
        ] {
            cases.push((
                format!("the value {outside:?}, which the set does not carry"),
                optimizer,
                declared(Value::String(outside.to_string())),
                Some("Type"),
            ));
        }
        cases.push((
            "a value that is not a string at all".to_string(),
            optimizer,
            declared(::serde_json::json!({"Fn::Join": []})),
            // No value of a published set either way, and what it fails is a constraint
            // neither validation stage judges, so it is left to the owning service
            // ([`ConstrainedProperty::admits`]).
            None,
        ));
        cases.push((
            "a type this stage holds no enumerated row for".to_string(),
            "AWS::SNS::Topic",
            ::serde_json::json!({"Type": "not-an-optimizer"}),
            None,
        ));
        for (case, resource_type, properties, outside) in cases {
            let refused = refusal(resource_type, &properties);
            assert_eq!(
                refused.as_ref().map(|refusal| refusal.message.clone()),
                outside.map(enum_reason),
                "case {case:?}: expected the failure for {outside:?}, got {refused:?}"
            );
        }
    }

    /// A declaration that leaves an enumerated property OUT is reported for the missing
    /// property rather than for the set: presence is judged before value.
    #[test]
    fn an_absent_enumerated_property_is_reported_as_missing() {
        let refused = refusal(
            crate::state::template::GLUE_TABLE_OPTIMIZER,
            &::serde_json::json!({
                "CatalogId": "000000000000",
                "DatabaseName": "lake",
                "TableName": "orders",
                "TableOptimizerConfiguration": {"RoleArn": "arn"},
            }),
        );
        assert_eq!(
            refused.as_ref().map(|refusal| refusal.message.clone()),
            Some(reason("Type")),
            "case \"an optimizer declaring no type\": expected the missing-property sentence, \
             got {refused:?}"
        );
    }

    /// Every enumerated row names a type once per property and publishes a non-empty set of
    /// values: a row with no values could never admit anything. A row this stage carries must
    /// not be one the PRE-DEPLOYMENT stage carries too — the two judge different stages, so a
    /// property in both would be refused there and never reach here.
    #[test]
    fn every_enumerated_row_publishes_a_set_this_stage_alone_judges() {
        for row in ENUMERATED_PROPERTIES {
            assert!(
                !row.admitted.is_empty(),
                "case {:?}: expected the row to publish values for {:?}",
                row.resource_type,
                row.property
            );
            let rows = ENUMERATED_PROPERTIES
                .iter()
                .filter(|other| {
                    other.resource_type == row.resource_type && other.property == row.property
                })
                .count();
            assert_eq!(
                rows, 1,
                "case {:?}: expected one row per type and property, got {rows}",
                row.resource_type
            );
            assert!(
                !crate::state::property_validation::CONSTRAINED_PROPERTIES
                    .iter()
                    .any(|other| {
                        other.resource_type == row.resource_type
                            && other.property == row.property
                    }),
                "case {:?}: expected {:?} to be judged by one stage only, the \
                 pre-deployment catalogue carries it too",
                row.resource_type,
                row.property
            );
        }
    }

    /// Every row names a type once, and no row is empty: a type whose row names no property
    /// would be a row this stage can never report anything for.
    #[test]
    fn every_row_names_one_type_and_at_least_one_property() {
        for row in REQUIRED_PROPERTIES {
            assert!(
                !row.required.is_empty(),
                "case {:?}: expected the row to name a property",
                row.resource_type
            );
            let rows = REQUIRED_PROPERTIES
                .iter()
                .filter(|other| other.resource_type == row.resource_type)
                .count();
            assert_eq!(
                rows, 1,
                "case {:?}: expected one row per type, got {rows}",
                row.resource_type
            );
        }
    }

    /// RULE: a property whose value its type's schema holds between published bounds is refused
    /// for any value outside them, at the location of THAT property and naming the bound
    /// keyword that failed — while every value inside them passes this stage.
    ///
    /// The rows span each published bound, one step past each of them, a value between them,
    /// each spelling a template gives a number (a JSON number and a quoted scalar), a value
    /// that is no number at all and a type this stage holds no bounded row for.
    #[test]
    fn a_value_outside_the_published_bounds_is_refused_naming_the_broken_keyword() {
        let configuration = crate::state::template::CLOUDFRONT_REALTIME_LOG_CONFIG;
        /// The members the configuration carries beside the one under test, so the VALUE is
        /// what each row judges.
        fn declared(sampling_rate: Value) -> Value {
            ::serde_json::json!({
                "Name": "edge-logs",
                "SamplingRate": sampling_rate,
                "Fields": ["timestamp"],
                "EndPoints": [{"StreamType": "Kinesis"}],
            })
        }
        /// One row: what it is about, the type, the declared document, and the property and
        /// bound keyword the validator must report — `None` for a document it must pass.
        struct Row {
            case: &'static str,
            resource_type: &'static str,
            properties: Value,
            broken: Option<(&'static str, &'static str)>,
        }
        let row = |case: &'static str,
                   resource_type: &'static str,
                   properties: Value,
                   broken: Option<(&'static str, &'static str)>| Row {
            case,
            resource_type,
            properties,
            broken,
        };
        let cases = [
            row(
                "the published minimum",
                configuration,
                declared(::serde_json::json!(1)),
                None,
            ),
            row(
                "the published maximum",
                configuration,
                declared(::serde_json::json!(100)),
                None,
            ),
            row(
                "a value between the bounds",
                configuration,
                declared(::serde_json::json!(37)),
                None,
            ),
            row(
                "one past the maximum",
                configuration,
                declared(::serde_json::json!(101)),
                Some(("SamplingRate", MAXIMUM_KEYWORD)),
            ),
            row(
                "one below the minimum",
                configuration,
                declared(::serde_json::json!(0)),
                Some(("SamplingRate", MINIMUM_KEYWORD)),
            ),
            row(
                "far below the minimum",
                configuration,
                declared(::serde_json::json!(-5)),
                Some(("SamplingRate", MINIMUM_KEYWORD)),
            ),
            row(
                "a bound written as the quoted scalar a YAML template gives one",
                configuration,
                declared(::serde_json::json!("100")),
                None,
            ),
            row(
                "a value past the maximum written as a quoted scalar",
                configuration,
                declared(::serde_json::json!("101")),
                Some(("SamplingRate", MAXIMUM_KEYWORD)),
            ),
            row(
                // What it breaks is the schema's `type`, a constraint this stage does not
                // judge, so it is left to the service that owns the resource.
                "a value that is no number at all",
                configuration,
                declared(::serde_json::json!({"Fn::Join": []})),
                None,
            ),
            row(
                "a type this stage holds no bounded row for",
                "AWS::SNS::Topic",
                ::serde_json::json!({"SamplingRate": 1000}),
                None,
            ),
        ];
        for Row {
            case,
            resource_type,
            properties,
            broken,
        } in &cases
        {
            let refused = refusal(resource_type, properties);
            assert_eq!(
                refused.as_ref().map(|refusal| refusal.message.clone()),
                broken.map(|(property, keyword)| range_reason(property, keyword)),
                "case {case:?}: expected the failure for {broken:?}, got {refused:?}"
            );
        }
    }

    /// The sentence a broken bound carries, which is the validator's own wording around the
    /// keyword it checked.
    #[test]
    fn the_range_reason_names_the_keyword_the_schema_states() {
        assert_eq!(
            range_reason("SamplingRate", MAXIMUM_KEYWORD),
            "Model validation failed (#/SamplingRate: failed validation constraint for keyword \
             [maximum])",
            "expected the schema validator's own wording for a broken maximum"
        );
        assert_eq!(
            range_reason("SamplingRate", MINIMUM_KEYWORD),
            "Model validation failed (#/SamplingRate: failed validation constraint for keyword \
             [minimum])",
            "expected the schema validator's own wording for a broken minimum"
        );
    }

    /// Every bounded row names a type once per property and states at least one bound, with the
    /// minimum no greater than the maximum: a row with neither bound could never report
    /// anything.
    #[test]
    fn every_bounded_row_states_a_range_it_can_judge() {
        for row in BOUNDED_PROPERTIES {
            assert!(
                row.minimum.is_some() || row.maximum.is_some(),
                "case {:?}: expected the row to state a bound for {:?}",
                row.resource_type,
                row.property
            );
            if let (Some(minimum), Some(maximum)) = (row.minimum, row.maximum) {
                assert!(
                    minimum <= maximum,
                    "case {:?}: expected {minimum} <= {maximum} for {:?}",
                    row.resource_type,
                    row.property
                );
            }
            let rows = BOUNDED_PROPERTIES
                .iter()
                .filter(|other| {
                    other.resource_type == row.resource_type && other.property == row.property
                })
                .count();
            assert_eq!(
                rows, 1,
                "case {:?}: expected one row per type and property, got {rows}",
                row.resource_type
            );
        }
    }

    /// RULE: a declared text value outside the LENGTH or the SPELLING its type's schema
    /// publishes fails the resource with the validator's clause for EVERY constraint it broke,
    /// and a value the schema admits is not refused here at all.
    ///
    /// The rows span what the rule generalises over: which keyword the value breaks
    /// (`minLength`, `maxLength`, `pattern`), each published bound and the value one past it,
    /// which character class the spelling is broken by (an upper-case letter, a leading
    /// separator), a value that is no text at all, and a type this stage holds no row for.
    #[test]
    fn text_outside_its_published_constraints_is_refused_naming_the_constraint() {
        /// (case, resource type, the declaration, the clauses the sentence must carry)
        type TextCase = (&'static str, &'static str, Value, Vec<String>);
        let repository = crate::state::template::ECR_REPOSITORY;
        let name = "RepositoryName";
        let spelling = keyword_clause(name, PATTERN_KEYWORD);
        let cases: Vec<TextCase> = vec![
            (
                "a name one character short of the published minimum",
                repository,
                ::serde_json::json!({"RepositoryName": "a"}),
                vec![keyword_clause(name, MIN_LENGTH_KEYWORD)],
            ),
            (
                "a name exactly as short as the published minimum admits",
                repository,
                ::serde_json::json!({"RepositoryName": "ab"}),
                Vec::new(),
            ),
            (
                "a name exactly as long as the published maximum admits",
                repository,
                ::serde_json::json!({"RepositoryName": "a".repeat(256)}),
                Vec::new(),
            ),
            (
                "a name one character past the published maximum",
                repository,
                ::serde_json::json!({"RepositoryName": "a".repeat(257)}),
                vec![keyword_clause(name, MAX_LENGTH_KEYWORD)],
            ),
            (
                // Two constraints at once: too short to be a name, and in no admitted spelling.
                "a name too short AND in a spelling the expression does not admit",
                repository,
                ::serde_json::json!({"RepositoryName": "A"}),
                vec![
                    keyword_clause(name, MIN_LENGTH_KEYWORD),
                    spelling.clone(),
                ],
            ),
            (
                "a name carrying an upper-case letter",
                repository,
                ::serde_json::json!({"RepositoryName": "Images"}),
                vec![spelling.clone()],
            ),
            (
                "a name opening with a separator",
                repository,
                ::serde_json::json!({"RepositoryName": "-images"}),
                vec![spelling.clone()],
            ),
            (
                "a name whose namespace separators the expression admits",
                repository,
                ::serde_json::json!({"RepositoryName": "team/sub__team/images-1.0"}),
                Vec::new(),
            ),
            (
                // What it breaks is the schema's `type`, which this stage does not judge.
                "a value that is no text at all",
                repository,
                ::serde_json::json!({"RepositoryName": {"Fn::Join": []}}),
                Vec::new(),
            ),
            (
                "a type this stage holds no text row for",
                "AWS::SNS::Topic",
                ::serde_json::json!({"RepositoryName": "Images"}),
                Vec::new(),
            ),
        ];
        for (case, resource_type, properties, clauses) in &cases {
            let refused = refusal(resource_type, properties);
            let expected = (!clauses.is_empty()).then(|| text_reason(clauses));
            assert_eq!(
                refused.as_ref().map(|refusal| refusal.message.clone()),
                expected,
                "case {case:?}: expected the failure {expected:?}, got {refused:?}"
            );
        }
    }

    /// The clause a broken text constraint carries, and the envelope several of them are written
    /// in: the location of the property and the keyword its value failed, one clause to a line
    /// where a value broke more than one.
    #[test]
    fn the_text_reasons_are_the_validators_own_wording() {
        let name = "RepositoryName";
        let too_short = keyword_clause(name, MIN_LENGTH_KEYWORD);
        let spelling = keyword_clause(name, PATTERN_KEYWORD);
        // (case, the clauses, the sentence the validator words for them)
        let rows: &[(&str, Vec<String>, &str)] = &[
            (
                "a name shorter than the published minimum",
                vec![too_short.clone()],
                "Model validation failed (#/RepositoryName: failed validation constraint for \
                 keyword [minLength])",
            ),
            (
                "a name longer than the published maximum",
                vec![keyword_clause(name, MAX_LENGTH_KEYWORD)],
                "Model validation failed (#/RepositoryName: failed validation constraint for \
                 keyword [maxLength])",
            ),
            (
                "a spelling the expression does not admit",
                vec![spelling.clone()],
                "Model validation failed (#/RepositoryName: failed validation constraint for \
                 keyword [pattern])",
            ),
            (
                "a value that broke both",
                vec![too_short, spelling],
                "Model validation failed (#/RepositoryName: failed validation constraint for \
                 keyword [minLength]\n#/RepositoryName: failed validation constraint for \
                 keyword [pattern])",
            ),
        ];
        for (case, clauses, expected) in rows {
            let worded = text_reason(clauses);
            assert_eq!(
                &worded, expected,
                "case {case:?}: expected the validator's own wording, got {worded:?}"
            );
        }
    }

    /// Every text row names a type once per property and states at least one constraint, with
    /// the minimum length no greater than the maximum: a row stating none could never report
    /// anything.
    #[test]
    fn every_text_row_states_a_constraint_it_can_judge() {
        for row in TEXT_PROPERTIES {
            assert!(
                row.min_length.is_some() || row.max_length.is_some() || row.pattern.is_some(),
                "case {:?}: expected the row to state a constraint for {:?}",
                row.resource_type,
                row.path
            );
            assert!(
                !row.path.is_empty(),
                "case {:?}: expected the row to name the instance it constrains, got no path",
                row.resource_type
            );
            if let (Some(minimum), Some(maximum)) = (row.min_length, row.max_length) {
                assert!(
                    minimum <= maximum,
                    "case {:?}: expected {minimum} <= {maximum} for {:?}",
                    row.resource_type,
                    row.path
                );
            }
            let rows = TEXT_PROPERTIES
                .iter()
                .filter(|other| {
                    other.resource_type == row.resource_type && other.path == row.path
                })
                .count();
            assert_eq!(
                rows, 1,
                "case {:?}: expected one row per type and property, got {rows}",
                row.resource_type
            );
        }
    }
}
