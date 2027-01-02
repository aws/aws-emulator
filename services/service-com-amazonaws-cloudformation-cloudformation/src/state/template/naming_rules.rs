// SPDX-License-Identifier: CC0-1.0

use super::*;

/// The naming rules the service that owns `resource_type` holds a name to.
///
/// Each bound is the owning service's OWN contract for the member a resource of the type is
/// created under — the `@length` in that service's Smithy model where it carries one, and
/// the limit that service's API reference publishes where the model does not. A type absent
/// from this catalogue has no bound a generated name could break (its name is assigned by
/// the service, or its owning API publishes none), so its generated name is left as built.
pub(super) fn naming_rules(resource_type: &str) -> Option<NameRules> {
    let rules = |max_characters: usize, characters: Characters| {
        Some(NameRules {
            max_characters,
            characters,
        })
    };
    match resource_type {
        // "Bucket names must be between 3 (min) and 63 (max) characters long", lowercase
        // (Amazon S3 bucket naming rules).
        S3_BUCKET => rules(63, Characters::LowercaseAlphanumeric),
        // An Amazon S3 ACCESS POINT's name is a DNS-compatible label of its own: "access point
        // names must be between 3 and 50 characters long", "can consist only of lowercase
        // letters, numbers, and hyphens" and "must begin and end with a letter or number"
        // (Amazon S3's access point naming rules) — and a name outside them is not one S3
        // Control can address at all, which it answers at URI-parse time rather than as a
        // refusal of the create. So a generated name is reduced to that set as well as fitted
        // to its length, exactly as a generated bucket name is.
        crate::state::provisioning::s3_access_point::S3_ACCESS_POINT => {
            rules(50, Characters::LowercaseAlphanumeric)
        }
        // A MULTI-REGION ACCESS POINT's name is the same kind of label, and that one its own
        // model fixes: `MultiRegionAccessPointName`, `@length(min: 0, max: 50)` with the
        // pattern `^[a-z0-9][-a-z0-9]{1,48}[a-z0-9]$` (Amazon S3 Control's own Smithy model,
        // `smithy_query(query="shape", shape="CreateMultiRegionAccessPointInput")`).
        crate::state::provisioning::s3control_resources::S3_MULTI_REGION_ACCESS_POINT => {
            rules(50, Characters::LowercaseAlphanumeric)
        }
        // A STORAGE LENS GROUP's name is `StorageLensGroupName`, `@length(min: 1, max: 64)`
        // with the pattern `^[a-zA-Z0-9\-\_]+$` (that same model,
        // `smithy_query(query="shape", shape="StorageLensGroup")`), which admits every
        // character a generated name is built from — letters, digits and the hyphen — so only
        // the LENGTH has to be fitted.
        crate::state::provisioning::s3control_resources::S3_STORAGE_LENS_GROUP => {
            rules(64, Characters::AsGenerated)
        }
        // IAM `CreateRole.RoleName`: `@length(min: 1, max: 64)` (`roleNameType`, IAM's own
        // Smithy model). A longer name is the 400 `ValidationError` IAM answers, which the
        // stack that declared the role then rolls back on.
        "AWS::IAM::Role" => rules(64, Characters::AsGenerated),
        // IAM `CreateUser.UserName`: `userNameType`, `@length(min: 1, max: 64)`.
        "AWS::IAM::User" => rules(64, Characters::AsGenerated),
        // IAM `CreateGroup.GroupName`: `groupNameType`, `@length(min: 1, max: 128)`.
        "AWS::IAM::Group" => rules(128, Characters::AsGenerated),
        // IAM `CreateInstanceProfile.InstanceProfileName`: `instanceProfileNameType`,
        // `@length(min: 1, max: 128)`.
        "AWS::IAM::InstanceProfile" => rules(128, Characters::AsGenerated),
        // IAM `CreatePolicy.PolicyName`: `policyNameType`, `@length(min: 1, max: 128)`.
        "AWS::IAM::ManagedPolicy" => rules(128, Characters::AsGenerated),
        // Amazon Data Firehose `CreateDeliveryStream.DeliveryStreamName`:
        // `@length(min: 1, max: 64)` (Firehose's own Smithy model).
        FIREHOSE_DELIVERY_STREAM => rules(64, Characters::AsGenerated),
        // Amazon AppStream 2.0's `Name` member, which `CreateFleet`, `CreateStack` and
        // `CreateImageBuilder` each take and all three of those types declare as their `Name`:
        // `Name`, pattern `^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,100}$` (that service's own model,
        // `smithy_query(query="operation", operation="CreateFleet")`) — so at most 101
        // characters, every one of which a generated name is already built from: letters,
        // digits and the hyphen are all admitted, and it starts with an alphanumeric because a
        // stack name does.
        crate::state::provisioner::appstream_resources::APPSTREAM_FLEET
        | crate::state::provisioner::appstream_resources::APPSTREAM_STACK
        | crate::state::provisioner::appstream_resources::APPSTREAM_IMAGE_BUILDER
        // An APP BLOCK's and an APPLICATION's `Name` is that same `Name` shape, which
        // `CreateAppBlock` and `CreateApplication` each take.
        | crate::state::provisioner::appstream_estate::APPSTREAM_APP_BLOCK
        | crate::state::provisioner::appstream_estate::APPSTREAM_APPLICATION
        // An ENTITLEMENT's is too, `CreateEntitlement` taking the entitlement's own `Name`
        // beside the stack it belongs to.
        | crate::state::provisioner::appstream_estate::APPSTREAM_ENTITLEMENT => {
            rules(101, Characters::AsGenerated)
        }
        // Amazon Personalize's `name` member, which every one of its creates takes and all
        // four
        // of the types this emulator provisions declare as their `Name`: `Name`,
        // `@length(min: 1, max: 63)` with the pattern `^[a-zA-Z0-9][a-zA-Z0-9\-_]*$` (that
        // service's own model), which a generated name is already inside — letters, digits and
        // the hyphen are all admitted, and it starts with a letter because a stack name does —
        // but may be longer than.
        crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET_GROUP
        | crate::state::provisioner::personalize_resources::PERSONALIZE_SCHEMA
        | crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET
        | crate::state::provisioner::personalize_resources::PERSONALIZE_EVENT_TRACKER => {
            rules(63, Characters::AsGenerated)
        }
        // Amazon Kinesis Data Streams `CreateStream.StreamName`: `@length(min: 1, max:
        // 128)` with the pattern `^[a-zA-Z0-9_.-]+$` (that service's own model), which
        // admits every character a generated name is built from.
        KINESIS_STREAM => rules(128, Characters::AsGenerated),
        // The same service's `CreateChannel.ChannelName` and
        // `RegisterStreamConsumer.ConsumerName`: each `@length(min: 1, max: 128)` with the
        // pattern `^[a-zA-Z0-9_.-]+$` (that service's own model), which admits every character
        // a generated name is built from.
        KINESIS_CHANNEL | KINESIS_STREAM_CONSUMER => rules(128, Characters::AsGenerated),
        // Amazon ECR `CreateRepository.repositoryName`: `RepositoryName`,
        // `@length(min: 2, max: 256)`, lowercase (Amazon ECR's own Smithy model).
        ECR_REPOSITORY => rules(256, Characters::LowercaseAlphanumeric),
        // Amazon ECR Public `CreateRepository.repositoryName`: `RepositoryName`,
        // `@length(min: 2, max: 205)`, lowercase (Amazon ECR Public's own Smithy model).
        ECR_PUBLIC_REPOSITORY => rules(205, Characters::LowercaseAlphanumeric),
        // CodeBuild `CreateReportGroup.name`: `ReportGroupName`,
        // `@length(min: 2, max: 128)` (CodeBuild's own Smithy model), which a generated
        // name is already inside character-wise and may only be longer than.
        CODEBUILD_REPORT_GROUP => rules(128, Characters::AsGenerated),
        // CodeBuild `CreateProject.name`: `ProjectName`, `@length(min: 2, max: 150)` with
        // pattern `^[A-Za-z0-9][A-Za-z0-9\-_]{1,149}$` (CodeBuild's own Smithy model),
        // which a generated name is already inside — letters, digits and the hyphen are all
        // admitted, and it starts with a letter because a stack name does — but may be
        // longer than.
        CODEBUILD_PROJECT => rules(150, Characters::AsGenerated),
        // CodeBuild `CreateFleet.name`: `FleetName`, `@length(min: 2, max: 128)` with pattern
        // `^[A-Za-z0-9][A-Za-z0-9\-_]{1,127}$` (CodeBuild's own Smithy model), which a
        // generated name is already inside — letters, digits and the hyphen are all admitted,
        // and it starts with a letter because a stack name does — but may be longer than.
        crate::state::provisioner::codebuild_fleets::CODEBUILD_FLEET => {
            rules(128, Characters::AsGenerated)
        }
        // CodeCommit `CreateRepository.repositoryName`: `RepositoryName`,
        // `@length(min: 1, max: 100)` with pattern `^[\w\.-]+$` (CodeCommit's own Smithy
        // model), which a generated name is already inside — letters, digits and the hyphen
        // are all admitted — but may be longer than.
        CODECOMMIT_REPOSITORY => rules(100, Characters::AsGenerated),
        // CodeArtifact `CreateDomain.domain`: `DomainName`, `@length(min: 2, max: 50)` with
        // pattern `^[a-z][a-z0-9\-]{0,48}[a-z0-9]$` (CodeArtifact's own Smithy model), which
        // admits no upper case and requires an alphanumeric at the end. The LEADING
        // character that pattern requires is a letter, which a generated name starts with
        // because a stack name does (`[a-zA-Z][-a-zA-Z0-9]*`) and the lower-casing keeps it
        // one; `within` itself only trims the edges to an alphanumeric.
        CODEARTIFACT_DOMAIN => rules(50, Characters::LowercaseAlphanumeric),
        // CodeArtifact `CreateRepository.repository`: `RepositoryName`,
        // `@length(min: 2, max: 100)` with pattern `^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$` (that
        // same model), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than.
        CODEARTIFACT_REPOSITORY => rules(100, Characters::AsGenerated),
        // CodePipeline `PipelineDeclaration.name`: `PipelineName`,
        // `@length(min: 1, max: 100)` (CodePipeline's own Smithy model).
        "AWS::CodePipeline::Pipeline" => rules(100, Characters::AsGenerated),
        // Amazon DynamoDB `CreateTable.TableName`: `TableName`,
        // `@length(min: 3, max: 255)` (DynamoDB's own Smithy model).
        "AWS::DynamoDB::Table" => rules(255, Characters::AsGenerated),
        // Amazon CloudWatch Logs `CreateLogGroup.logGroupName`: `LogGroupName`,
        // `@length(min: 1, max: 512)` (CloudWatch Logs's own Smithy model).
        "AWS::Logs::LogGroup" => rules(512, Characters::AsGenerated),
        // The same service's `CreateLogStream.logStreamName` (`LogStreamName`) and
        // `PutMetricFilter.filterName` (`FilterName`): each `@length(min: 1, max: 512)` with
        // pattern `^[^:*]*$` (that same model), which a generated name is already inside —
        // it carries neither a colon nor an asterisk — but may be longer than.
        crate::state::provisioning::logs_resources::LOGS_LOG_STREAM
        | crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER => {
            rules(512, Characters::AsGenerated)
        }
        // Amazon SageMaker AI `CreateModel.ModelName`, `CreateEndpointConfig.\
        // EndpointConfigName`, `CreateEndpoint.EndpointName`, `CreateNotebookInstance.\
        // NotebookInstanceName` and `CreateNotebookInstanceLifecycleConfig.\
        // NotebookInstanceLifecycleConfigName`: each `@length(min: 0, max: 63)` with a pattern
        // admitting letters, digits and inner hyphens and requiring an alphanumeric at each
        // end (`^[a-zA-Z0-9](-*[a-zA-Z0-9])*$`, and the model's
        // `^[a-zA-Z0-9]([\-a-zA-Z0-9]*[a-zA-Z0-9])?$`, in SageMaker's own Smithy model) —
        // which a generated name is already inside, since it starts with a stack name's
        // leading letter and carries only letters, digits and single hyphens, but may be
        // longer than.
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_MODEL
        | crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT_CONFIG
        | crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT
        | crate::state::provisioner::sagemaker_resources::SAGEMAKER_NOTEBOOK_INSTANCE
        | crate::state::provisioner::sagemaker_resources::SAGEMAKER_NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG => {
            rules(63, Characters::AsGenerated)
        }
        // The same service's `CreateImage.ImageName`: `@length(min: 1, max: 63)` with pattern
        // `^[a-zA-Z0-9]([-.]?[a-zA-Z0-9]){0,62}$` (SageMaker's own Smithy model), which admits
        // letters, digits and single inner hyphens and dots and requires an alphanumeric at each
        // end — a generated name is already inside it and may only be longer than it. The type
        // publishes `ImageName` "Required: Yes", so the name a stack's image carries is the
        // declared one; this bound is what a declaration leaving it out would be held to.
        crate::state::provisioning::sagemaker_image::SAGEMAKER_IMAGE => {
            rules(63, Characters::AsGenerated)
        }
        // The same service's `CreateDomain.DomainName`, `CreateUserProfile.UserProfileName` and
        // `CreateSpace.SpaceName`: each `@length(min: 0, max: 63)` with that same pattern
        // (`^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, in SageMaker's own Smithy model), which a
        // generated name is already inside and may only be longer than. The domain's name is
        // the one CloudFormation generates for a declaration that states none; a member of a
        // domain is identified by its own name, so a declaration states that
        // ([`crate::state::provisioning::model_validation`]).
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN
        | crate::state::provisioning::sagemaker_studio::SAGEMAKER_USER_PROFILE
        | crate::state::provisioning::sagemaker_studio::SAGEMAKER_SPACE => {
            rules(63, Characters::AsGenerated)
        }
        // The same service's entities beside them, whose creates each take the resource's own
        // name: `CreateAlgorithm.AlgorithmName`, `CreateHub.HubName`,
        // `CreateModelCard.ModelCardName`, `CreateAppImageConfig.AppImageConfigName`,
        // `CreateStudioLifecycleConfig.StudioLifecycleConfigName`,
        // `CreateCodeRepository.CodeRepositoryName`, `CreateModelPackage.ModelPackageName` and
        // `CreateAIWorkloadConfig.AIWorkloadConfigName` are each at most 63 characters with the
        // pattern that admits letters, digits and inner hyphens
        // (`^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, in SageMaker's own Smithy model), which a
        // generated name is already inside and may only be longer than.
        crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ALGORITHM
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_HUB
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_MODEL_CARD
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_APP_IMAGE_CONFIG
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_STUDIO_LIFECYCLE_CONFIG
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_CODE_REPOSITORY
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_MODEL_PACKAGE
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_AI_WORKLOAD_CONFIG => {
            rules(63, Characters::AsGenerated)
        }
        // The experiment-entity family of that same service, whose names run to 120 characters
        // under that same pattern (`CreateExperiment.ExperimentName`,
        // `CreateTrialComponent.TrialComponentName`, `CreateAction.ActionName`,
        // `CreateArtifact.ArtifactName` and `CreateContext.ContextName`, whose
        // `ExperimentEntityName` and `ContextName` are `@length(min: 1, max: 120)` in that
        // model).
        crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_EXPERIMENT
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_TRIAL_COMPONENT
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ACTION
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ARTIFACT
        | crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_CONTEXT => {
            rules(120, Characters::AsGenerated)
        }
        // And the FEATURE GROUP, whose `CreateFeatureGroup.FeatureGroupName` is
        // `@length(min: 1, max: 64)` with a pattern admitting letters, digits and inner
        // underscores and hyphens (`^[a-zA-Z0-9]([_-]*[a-zA-Z0-9]){0,63}$`, in that same model),
        // which a generated name is already inside and may only be longer than.
        crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_FEATURE_GROUP => {
            rules(64, Characters::AsGenerated)
        }
        // AWS IoT `CreateAuthorizer.authorizerName`: `AuthorizerName`,
        // `@length(min: 1, max: 128)` with pattern `^[\w=,@-]+$` (AWS IoT's own Smithy
        // model), which a generated name is already inside — letters, digits and the hyphen
        // are all admitted — but may be longer than.
        crate::state::provisioning::iot_authorizer::IOT_AUTHORIZER => rules(128, Characters::AsGenerated),
        // AWS IoT `CreateProvisioningTemplate.templateName`: `TemplateName`,
        // `@length(min: 1, max: 36)` with pattern `^[0-9A-Za-z_-]+$` (AWS IoT's own Smithy
        // model), which a generated name is already inside — letters, digits and the hyphen
        // are all admitted — but is very likely longer than.
        crate::state::provisioning::iot_provisioning_resources::IOT_PROVISIONING_TEMPLATE => {
            rules(36, Characters::AsGenerated)
        }
        // The same service's `CreateRoleAlias.roleAlias`: `RoleAlias`,
        // `@length(min: 1, max: 128)` with pattern `^[\w=,@-]+$` (that same model), which a
        // generated name is already inside but may be longer than.
        crate::state::provisioning::iot_provisioning_resources::IOT_ROLE_ALIAS => {
            rules(128, Characters::AsGenerated)
        }
        // The same service's `CreateThing.thingName`: `ThingName`,
        // `@length(min: 1, max: 128)` with pattern `^[a-zA-Z0-9:_-]+$` (AWS IoT's own Smithy
        // model), which a generated name is already inside — letters, digits and the hyphen
        // are all admitted — but may be longer than.
        crate::state::provisioning::iot_thing::IOT_THING => rules(128, Characters::AsGenerated),
        // The same service's `CreateStream.streamId` and `CreateOTAUpdate.otaUpdateId`:
        // `StreamId` and `OTAUpdateId`, each `@length(min: 1, max: 128)` with pattern
        // `^[a-zA-Z0-9_-]+$` (AWS IoT's own Smithy model), which a generated name is already
        // inside — letters, digits and the hyphen are all admitted — but may be longer than.
        crate::state::provisioning::iot_ota_resources::IOT_STREAM
        | crate::state::provisioning::iot_ota_resources::IOT_OTA_UPDATE => {
            rules(128, Characters::AsGenerated)
        }
        // The same service's `CreateTopicRule.ruleName`: `RuleName`,
        // `@length(min: 1, max: 128)` with pattern `^[a-zA-Z0-9_]+$` (AWS IoT's own Smithy
        // model), which admits letters, digits and the UNDERSCORE and no hyphen at all — so a
        // generated name's separators are what one breaks, beside the bound.
        crate::state::provisioning::iot_topic_rule::IOT_TOPIC_RULE => {
            rules(128, Characters::AlphanumericUnderscore)
        }
        // AWS Signer's `PutSigningProfile.profileName`: `ProfileName`,
        // `@length(min: 2, max: 64)` with pattern `^[a-zA-Z0-9_]{2,}$` (that service's own Smithy
        // model), which admits letters, digits and the UNDERSCORE and no hyphen at all — so a
        // generated name's separators are what one breaks, beside the bound. Every signing
        // profile is created under such a name: the type's `ProfileName` is a value AWS Signer
        // assigns rather than an input ([`crate::state::provisioning::code_signing`]), so the
        // identifier CloudFormation computes is the one the profile is created under.
        crate::state::provisioning::code_signing::SIGNER_SIGNING_PROFILE => {
            rules(64, Characters::AlphanumericUnderscore)
        }
        // Amazon CloudWatch `PutMetricAlarm.AlarmName` / `PutCompositeAlarm.AlarmName`:
        // `AlarmName`, `@length(min: 1, max: 255)` (CloudWatch's own Smithy model).
        "AWS::CloudWatch::Alarm"
        | crate::state::provisioner::cloudwatch_composite_alarms::CLOUDWATCH_COMPOSITE_ALARM => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon CloudWatch `PutDashboard.DashboardName`: "The maximum length is 255, and
        // valid characters are A-Z, a-z, 0-9, \"-\", and \"_\""
        // (`PutDashboardInput$DashboardName`) — the CloudWatch model carries no `@length` for
        // it, and a generated name is already inside that character set but may be longer
        // than the bound.
        CLOUDWATCH_DASHBOARD => rules(255, Characters::AsGenerated),
        // AWS Secrets Manager `CreateSecret.Name`: `NameType`,
        // `@length(min: 1, max: 512)` (Secrets Manager's own Smithy model).
        "AWS::SecretsManager::Secret" => rules(512, Characters::AsGenerated),
        // AWS Lambda `CreateFunction.FunctionName`: the modelled 140 characters covers the
        // full ARN — "If you specify only the function name, it is limited to 64 characters
        // in length" (`FunctionName`, AWS Lambda API reference).
        "AWS::Lambda::Function" => rules(64, Characters::AsGenerated),
        // AWS Lambda `AddPermission.StatementId`: `StatementId`, `@length(min: 1, max: 100)`
        // with pattern `^([a-zA-Z0-9-_]+)$` (AWS Lambda's own Smithy model). The statement a
        // stack declares is added under THIS resource's generated identifier — its physical
        // id is the statement id — so that identifier is held to the same bound every other
        // generated name is: a generated name is already inside the character set, since
        // letters, digits and the hyphen are all admitted, but may be longer than the bound.
        "AWS::Lambda::Permission" => rules(100, Characters::AsGenerated),
        // The same service's `AddLayerVersionPermission.StatementId`: that same `StatementId`,
        // `@length(min: 1, max: 100)` with pattern `^([a-zA-Z0-9-_]+)$` (that same model). The
        // statement a layer version's grant declares is added under THIS resource's generated
        // identifier too — the type publishes no statement id of its own
        // ([`crate::state::provisioning::lambda_resource_grants`]) — so that identifier is held
        // to the same bound.
        "AWS::Lambda::LayerVersionPermission" => rules(100, Characters::AsGenerated),
        // The same service's `PublishLayerVersion.LayerName`: `LayerName`,
        // `@length(min: 1, max: 140)`, whose bare-name branch is `[a-zA-Z0-9-_]+` (that same
        // model) — the layer a version is published under is the generated name wherever the
        // declaration states none, and such a name may be longer than the bound.
        "AWS::Lambda::LayerVersion" => rules(140, Characters::AsGenerated),
        // AWS Step Functions `CreateStateMachine.name` and `CreateActivity.name`: each
        // `Name`, `@length(min: 1, max: 80)` (that service's own Smithy model). A name "must
        // not contain" white space, brackets, wildcards, that member's listed special
        // characters, control characters or surrogates (`CreateStateMachineInput$name`) —
        // none of which a generated name carries — so the bound is what one may break.
        STEP_FUNCTIONS_STATE_MACHINE | STEP_FUNCTIONS_ACTIVITY => {
            rules(80, Characters::AsGenerated)
        }
        // The same service's `CreateStateMachineAlias.name`: `CharacterRestrictedName`,
        // `@length(min: 1, max: 80)` with the pattern
        // `^(?=.*[a-zA-Z_\-\.])[a-zA-Z0-9_\-\.]+$` (that same model) — a generated name is
        // already inside that character set, since letters, digits and the hyphen are all
        // admitted, so the bound is what one may break. An alias's generated name is the name
        // the create is made under, the identity in force being the ARN that service answers
        // ([`crate::state::provisioning::step_functions_versions_and_aliases`]).
        crate::state::provisioning::step_functions_versions_and_aliases::STEP_FUNCTIONS_STATE_MACHINE_ALIAS => {
            rules(80, Characters::AsGenerated)
        }
        // AppConfig `CreateApplication.Name`, `CreateEnvironment.Name` and
        // `CreateDeploymentStrategy.Name`: each `Name`, `@length(min: 1, max: 64)`
        // (AppConfig's own Smithy model), which a generated name is already inside
        // character-wise and may only be longer than.
        APPCONFIG_APPLICATION | APPCONFIG_ENVIRONMENT | APPCONFIG_DEPLOYMENT_STRATEGY => {
            rules(64, Characters::AsGenerated)
        }
        // The same service's `CreateConfigurationProfile.Name`: `LongName`,
        // `@length(min: 1, max: 128)` (that same model), the one of the four that takes the
        // longer name.
        APPCONFIG_CONFIGURATION_PROFILE => rules(128, Characters::AsGenerated),
        // The same service's `CreateExperimentDefinition.Name`:
        // `NameWithReservedAwsPrefix`, pattern `^(?!AWS\.).{1,64}$` (that same model) — any
        // character, at most 64 of them, as long as the name does not open with the prefix
        // AppConfig reserves for its own definitions, which a generated name never does.
        APPCONFIG_EXPERIMENT_DEFINITION => rules(64, Characters::AsGenerated),
        // The same service's `CreateExtension.Name`: `ExtensionOrParameterName`, pattern
        // `^[^\/#:\n]{1,64}$` (that same model) — at most 64 characters, none of them a slash,
        // a hash, a colon or a newline, which a generated name carries none of. (An extension
        // ASSOCIATION declares no name at all, so it has no row here: AppConfig identifies one
        // only by the id it mints for it.)
        APPCONFIG_EXTENSION => rules(64, Characters::AsGenerated),
        // Amazon SQS `CreateQueue.QueueName`: "A queue name can have up to 80 characters"
        // (Amazon SQS API reference) — SQS's model carries no `@length` for it.
        SQS_QUEUE => rules(80, Characters::AsGenerated),
        // Amazon EventBridge Pipes `CreatePipe.Name`: `PipeName`, `@length(min: 1, max: 64)`
        // with pattern `^[\.\-_A-Za-z0-9]+$` (that service's own Smithy model), which a
        // generated name is already inside — letters, digits and the hyphen are all admitted —
        // but may be longer than. A pipe's name is also this type's physical id ("Ref returns
        // the pipe name"), so a declaration that names no pipe is created under the generated
        // name and that name has to be one `CreatePipe` takes.
        PIPES_PIPE => rules(64, Characters::AsGenerated),
        // Amazon MemoryDB `CreateParameterGroup.ParameterGroupName` and
        // `CreateSubnetGroup.SubnetGroupName`: that service's model carries no `@length` for
        // either, and its own rule for a resource name — the one its refusal states — is at
        // most 40 characters, beginning with a letter, letters, digits and inner hyphens
        // only (`crate::state::provisioner::memorydb_groups`). A MemoryDB name is also a
        // CASE-INSENSITIVE identifier, stored folded, so a generated name is fitted to the
        // lower-case spelling the group will exist under rather than to one that only
        // resolves to it.
        MEMORYDB_PARAMETER_GROUP | MEMORYDB_SUBNET_GROUP => {
            rules(40, Characters::LowercaseAlphanumeric)
        }
        // Amazon MemoryDB `CreateUser.UserName` and `CreateACL.ACLName`: the user name's own
        // `@pattern` is `^[a-zA-Z][a-zA-Z0-9\-]*$` with no `@length` at all, and that
        // service's own rule for a resource name — the one its refusal states — is at most 40
        // characters, beginning with a letter, letters, digits and inner hyphens only
        // (`crate::state::provisioner::memorydb_access`). A MemoryDB name is also a
        // CASE-INSENSITIVE identifier, stored folded, so a generated name is fitted to the
        // lower-case spelling the resource will exist under rather than to one that only
        // resolves to it — exactly as either group's is.
        crate::state::provisioner::memorydb_access::MEMORYDB_USER
        | crate::state::provisioner::memorydb_access::MEMORYDB_ACL => {
            rules(40, Characters::LowercaseAlphanumeric)
        }
        // Amazon SNS `CreateTopic.Name`: topic names "must be between 1 and 256 characters
        // long" (Amazon SNS API reference) — SNS's model carries no `@length` for it.
        SNS_TOPIC => rules(256, Characters::AsGenerated),
        // Amazon SES `CreateConfigurationSet.ConfigurationSet.Name`: that member's own rule
        // is "Contain only letters (a-z, A-Z), numbers (0-9), underscores (_), or dashes
        // (-)" and "Contain 64 characters or fewer" (`ConfigurationSet$Name`, Amazon SES's
        // own Smithy model) — a generated name is already inside that character set, since
        // letters, digits and the hyphen are all admitted, but may be longer than the bound.
        SES_CONFIGURATION_SET => rules(64, Characters::AsGenerated),
        // Amazon SES `CreateReceiptRuleSet.RuleSetName` and `CreateReceiptRule.Rule.Name`:
        // each member's own rule is "Contain only ASCII letters (a-z, A-Z), numbers (0-9),
        // underscores (_), or dashes (-)" (a rule's name admits periods too), "Start and end
        // with a letter or number" and "Contain 64 characters or fewer"
        // (`ReceiptRuleSetName` and `ReceiptRule$Name`, Amazon SES's own Smithy model) — a
        // generated name is already inside both character sets and starts and ends with one
        // of their characters, but may be longer than the bound.
        SES_RECEIPT_RULE_SET | SES_RECEIPT_RULE => rules(64, Characters::AsGenerated),
        // Amazon ECS `CreateCluster.clusterName`: "Up to 255 letters (uppercase and
        // lowercase), numbers, underscores, and hyphens are allowed" (Amazon ECS API
        // reference) — ECS's model carries no `@length` for it.
        ECS_CLUSTER => rules(255, Characters::AsGenerated),
        // The same service's `CreateCapacityProvider.name`: "Up to 255 characters are
        // allowed. They include letters (both upper and lowercase letters), numbers,
        // underscores (_), and hyphens (-)" (`CreateCapacityProviderRequest$name`) — ECS's
        // model carries no `@length` for it either, and a generated name is already inside
        // that character set but may be longer than the bound.
        crate::state::provisioner::ecs_capacity_providers::ECS_CAPACITY_PROVIDER => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon EKS `CreateCluster.name`: "The unique name to give to your cluster", whose
        // own `@length` is 1..100 and whose pattern is `^[0-9A-Za-z][A-Za-z0-9\-_]*$`
        // (`ClusterName` in that service's model) — a generated name is inside that
        // character set and starts with one of its characters, but may be longer than the
        // bound.
        EKS_CLUSTER => rules(100, Characters::AsGenerated),
        // AWS Batch `CreateComputeEnvironment.computeEnvironmentName`,
        // `CreateJobQueue.jobQueueName` and `RegisterJobDefinition.jobDefinitionName`: each
        // "can be up to 128 characters long. It can contain uppercase and lowercase letters,
        // numbers, hyphens (-), and underscores (_)" (those members' own docs) — Batch's model
        // types them all as plain strings.
        // The same service's `CreateSchedulingPolicy.name` ("up to 128 letters long … It can
        // contain uppercase and lowercase letters, numbers, hyphens (-), and underscores (_)")
        // and `CreateQuotaShare.quotaShareName` ("up to 128 characters long", the same charset)
        // are the same rule, so the sharing plane's two types share the arm.
        // `CreateConsumableResource.consumableResourceName` is bounded the same way by that
        // type's own schema (`ConsumableResourceName`, 1..128), so it shares it too.
        BATCH_COMPUTE_ENVIRONMENT
        | BATCH_JOB_QUEUE
        | BATCH_JOB_DEFINITION
        | BATCH_QUOTA_SHARE
        | BATCH_SCHEDULING_POLICY
        | BATCH_CONSUMABLE_RESOURCE
        | BATCH_SERVICE_ENVIRONMENT => rules(128, Characters::AsGenerated),
        // Elastic Load Balancing `CreateLoadBalancer.Name` and
        // `CreateTargetGroup.Name`: each "can have a maximum of 32 characters" (Elastic
        // Load Balancing API reference) — the ELBv2 model carries no `@length` for either.
        // The same service's `CreateTrustStore.Name` is bounded by its own model
        // (`TrustStoreName`, `@length(min: 1, max: 32)` with pattern
        // `^([a-zA-Z0-9]+-)*[a-zA-Z0-9]+$`), which a generated name's character set satisfies.
        ELB_LOAD_BALANCER | ELB_TARGET_GROUP | ELB_TRUST_STORE => {
            rules(32, Characters::AsGenerated)
        }
        // Amazon S3 Tables `CreateTableBucket.name`: `TableBucketName`,
        // `@length(min: 3, max: 63)` with pattern `^[0-9a-z-]*$` (that service's own Smithy
        // model), which admits no upper case; that service also holds a name to beginning
        // and ending with an alphanumeric, which is what this character set trims to.
        S3TABLES_TABLE_BUCKET => rules(63, Characters::LowercaseAlphanumeric),
        // Amazon S3 Vectors `CreateVectorBucket.vectorBucketName` and
        // `CreateIndex.indexName`: each `@length(min: 3, max: 63)` with pattern
        // `[a-z0-9][a-z0-9-.]{1,61}[a-z0-9]` (that service's own Smithy model), which
        // admits no upper case and requires an alphanumeric at each end.
        S3VECTORS_VECTOR_BUCKET | S3VECTORS_INDEX => {
            rules(63, Characters::LowercaseAlphanumeric)
        }
        // Amazon RDS `DBInstanceIdentifier` / `DBClusterIdentifier`: each "must contain
        // from 1 to 63 letters, numbers, or hyphens", "can't end with a hyphen or contain
        // two consecutive hyphens", and is "stored as all lowercase" (Amazon RDS API
        // reference) — RDS's model carries no `@length` for either.
        "AWS::RDS::DBInstance" | "AWS::RDS::DBCluster"
        // Amazon DocumentDB's cluster and instance identifiers are the same members of the
        // same front door, created by the same calls
        // ([`crate::state::provisioner::docdb_resources`]), so a name CloudFormation
        // generates for one is held to the same rules — and
        // `com.amazonaws.docdb#CreateDBClusterMessage$DBClusterIdentifier` states them in
        // the same words ("Must contain from 1 to 63 letters, numbers, or hyphens", "This
        // parameter is stored as a lowercase string").
        | crate::state::provisioner::docdb_resources::DOCDB_DB_CLUSTER
        | crate::state::provisioner::docdb_resources::DOCDB_DB_INSTANCE
        // Amazon Neptune's cluster identifier is the same member of the same front door,
        // created by the same call ([`crate::state::provisioner::neptune_relational`]), and
        // `com.amazonaws.neptune#CreateDBClusterMessage$DBClusterIdentifier` states the rules
        // in the same words ("Must contain from 1 to 63 letters, numbers, or hyphens", "This
        // parameter is stored as a lowercase string") — as does
        // `CreateDBInstanceMessage$DBInstanceIdentifier` for a member instance's.
        | crate::state::provisioner::neptune_relational::NEPTUNE_DB_CLUSTER
        | crate::state::provisioner::neptune_relational::NEPTUNE_DB_INSTANCE => {
            rules(63, Characters::LowercaseAlphanumeric)
        }
        // The Amazon RDS GROUP names, each created under a member whose own doc says "This
        // value is stored as a lowercase string" — so a name carrying upper case names a
        // group that service does not hold:
        // `CreateDBParameterGroup.DBParameterGroupName` ("Must be 1 to 255 letters,
        // numbers, or hyphens", "First character must be a letter", "Can't end with a
        // hyphen or contain two consecutive hyphens"),
        // `CreateDBClusterParameterGroup.DBClusterParameterGroupName` (whose name a modify
        // answers with, `DBClusterParameterGroupNameMessage$DBClusterParameterGroupName`,
        // states "from 1 to 255 letters or numbers") and
        // `CreateDBSubnetGroup.DBSubnetGroupName` ("Must contain no more than 255 letters,
        // numbers, periods, underscores, spaces, or hyphens", "First character must be a
        // letter") and `CreateOptionGroup.OptionGroupName` ("Must be 1 to 255 letters,
        // digits, or hyphens", "First character must be a letter", "Can't end with a hyphen
        // or contain two consecutive hyphens") — RDS's model carries no `@length` for any of
        // them.
        "AWS::RDS::DBParameterGroup"
        | "AWS::RDS::DBClusterParameterGroup"
        | crate::state::provisioner::rds_option_groups::RDS_OPTION_GROUP
        | "AWS::RDS::DBSubnetGroup"
        // Amazon Neptune's groups are the same members of the same front door, so a name
        // CloudFormation generates for one is held to the same rules
        // ([`crate::state::provisioner::neptune_relational`]).
        | crate::state::provisioner::neptune_relational::NEPTUNE_DB_PARAMETER_GROUP
        | crate::state::provisioner::neptune_relational::NEPTUNE_DB_CLUSTER_PARAMETER_GROUP
        | crate::state::provisioner::neptune_relational::NEPTUNE_DB_SUBNET_GROUP
        // Amazon DocumentDB's groups are the same members of the same front door, for the
        // reason its cluster identifier above is.
        | crate::state::provisioner::docdb_resources::DOCDB_DB_SUBNET_GROUP
        | crate::state::provisioner::docdb_resources::DOCDB_DB_CLUSTER_PARAMETER_GROUP => {
            rules(255, Characters::LowercaseAlphanumeric)
        }
        // The Amazon ElastiCache identifiers a stack GENERATES a name for, each created under
        // a member whose own doc says the value "is stored as a lowercase string" — so a name
        // carrying upper case names a resource that service does not hold under it, the
        // position the Amazon RDS identifiers above are in:
        // `CreateCacheCluster.CacheClusterId` ("A name must contain from 1 to 50 alphanumeric
        // characters or hyphens", "The first character must be a letter", "A name cannot end
        // with a hyphen or contain two consecutive hyphens"),
        // `CreateReplicationGroup.ReplicationGroupId` (the same rule with 40 characters) and
        // `CreateCacheSubnetGroup.CacheSubnetGroupName` ("Must contain no more than 255
        // alphanumeric characters or hyphens") — ElastiCache's model carries no `@length` for
        // any of them.
        crate::state::provisioner::elasticache_caches::ELASTICACHE_CACHE_CLUSTER => {
            rules(50, Characters::LowercaseAlphanumeric)
        }
        crate::state::provisioner::elasticache_replication_groups::ELASTICACHE_REPLICATION_GROUP => {
            rules(
                crate::state::provisioner::elasticache_replication_groups::REPLICATION_GROUP_ID_MAX_CHARACTERS,
                Characters::LowercaseAlphanumeric,
            )
        }
        crate::state::provisioner::elasticache_subnet_groups::ELASTICACHE_SUBNET_GROUP => {
            rules(255, Characters::LowercaseAlphanumeric)
        }
        // Amazon RDS `CreateDBSnapshot.DBSnapshotIdentifier`: "must contain from 1 to 255
        // letters, numbers, or hyphens", "first character must be a letter" and "can't end
        // with a hyphen or contain two consecutive hyphens" (that member's own doc) — RDS's
        // model carries no `@length` for it. The identifier is stored as the caller spelled
        // it, unlike the lower-cased identifiers around it, so a generated name for this one
        // only has its LENGTH held.
        crate::state::provisioner::rds_snapshots::RDS_DB_SNAPSHOT => {
            rules(255, Characters::AsGenerated)
        }
        // `CreateDBClusterSnapshot.DBClusterSnapshotIdentifier`,
        // `CreateDBClusterEndpoint.DBClusterEndpointIdentifier` and
        // `CreateGlobalCluster.GlobalClusterIdentifier`: each "must contain from 1 to 63
        // letters, numbers, or hyphens", "first character must be a letter" and "can't end
        // with a hyphen or contain two consecutive hyphens" (those members' own docs), and
        // each states "this parameter is stored as a lowercase string" — so a name carrying
        // upper case names a resource that service does not hold under it, the position the
        // group names above are in.
        crate::state::provisioner::rds_snapshots::RDS_CLUSTER_SNAPSHOT
        | crate::state::provisioner::rds_cluster_endpoints::RDS_DB_CLUSTER_ENDPOINT
        | crate::state::provisioner::rds_global_clusters::RDS_GLOBAL_CLUSTER
        // Amazon Neptune's global database is the same member of the same call.
        | crate::state::provisioner::neptune_relational::NEPTUNE_GLOBAL_CLUSTER
        // So is Amazon DocumentDB's global cluster: its own model declares that member
        // `@length(min: 1, max: 255)` with pattern `^[A-Za-z][0-9A-Za-z-:._]*$`
        // (`smithy_query(query="operation", operation="CreateGlobalCluster")` on that control
        // plane's model), and the one front door that serves all three holds a global cluster's
        // identifier to the Amazon RDS identifier rule above — so a generated name is held to
        // the stricter of the two, which is the one the create would refuse it by.
        | crate::state::provisioner::docdb_resources::DOCDB_GLOBAL_CLUSTER => {
            rules(63, Characters::LowercaseAlphanumeric)
        }
        // Amazon RDS `CreateEventSubscription.SubscriptionName`: "The name of the
        // subscription", whose one published constraint is "The name must be less than 255
        // characters" (that member's own doc) — RDS's model carries no `@length` for it. That
        // member states no case folding, so a generated name is held as generated and only the
        // LENGTH is a bound one could break.
        crate::state::provisioner::rds_event_subscriptions::RDS_EVENT_SUBSCRIPTION
        // Amazon DocumentDB's subscription is the same member of the same call on the one
        // front door that serves both control planes, and so is Amazon Neptune's.
        | crate::state::provisioner::docdb_resources::DOCDB_EVENT_SUBSCRIPTION
        | crate::state::provisioner::neptune_relational::NEPTUNE_EVENT_SUBSCRIPTION => {
            rules(254, Characters::AsGenerated)
        }
        // Amazon RDS `CreateDBProxy.DBProxyName`: `@length(min: 1, max: 63)` with pattern
        // `^[a-zA-Z](?:-?[a-zA-Z0-9]+)*$` (`smithy_query(query="operation",
        // operation="CreateDBProxy")`) — which, unlike the identifiers above, is NOT folded
        // to lower case, and admits only the letters, digits and single hyphens a generated
        // name is already built from; the bound is what such a name may break.
        RDS_DB_PROXY => rules(63, Characters::AsGenerated),
        // Amazon Redshift `CreateCluster.ClusterIdentifier`: "Must contain from 1 to 63
        // alphanumeric characters or hyphens", "Alphabetic characters must be lowercase",
        // "Cannot end with a hyphen or contain two consecutive hyphens" (that member's own
        // doc) — Redshift's model carries no `@length` for it.
        REDSHIFT_CLUSTER => rules(63, Characters::LowercaseAlphanumeric),
        // Amazon Redshift `CreateClusterSubnetGroup.ClusterSubnetGroupName`: "Must contain
        // no more than 255 alphanumeric characters or hyphens" (that member's own doc) —
        // Redshift's model carries no `@length` for it. That member also states "Amazon
        // Redshift stores the value as a lowercase string", so a name carrying upper case
        // names a group that service does not hold under it — the position the Amazon RDS
        // group names above are in.
        REDSHIFT_CLUSTER_SUBNET_GROUP => rules(255, Characters::LowercaseAlphanumeric),
        // Amazon Redshift `CreateClusterParameterGroup.ParameterGroupName`: "Must be 1 to 255
        // alphanumeric characters or hyphens", "First character must be a letter", "Cannot end
        // with a hyphen or contain two consecutive hyphens" (that member's own doc) —
        // Redshift's model carries no `@length` for it. That member also states "This value is
        // stored as a lower-case string", so a name carrying upper case names a group that
        // service does not hold under it — the position the Amazon RDS group names above are
        // in.
        crate::state::provisioner::redshift_parameter_groups::REDSHIFT_CLUSTER_PARAMETER_GROUP => {
            rules(255, Characters::LowercaseAlphanumeric)
        }
        // Amazon Redshift `CreateSnapshotCopyGrant.SnapshotCopyGrantName`: "Must contain from 1
        // to 63 alphanumeric characters or hyphens", "Alphabetic characters must be lowercase",
        // "First character must be a letter", "Cannot end with a hyphen or contain two
        // consecutive hyphens" (that member's own doc) — Redshift's model carries no `@length`
        // for it. Lower case is required of the value itself, so a name carrying upper case
        // names a grant that service does not hold — the position the group names above are in.
        // The three remaining constraints need no further rule here: [`within`] gives this
        // character set a name that begins and ends with an alphanumeric and collapses a run
        // of separators to ONE hyphen, and that leading alphanumeric is a LETTER because a
        // stack name is `[a-zA-Z][-a-zA-Z0-9]*`, so only the LENGTH is a bound a generated
        // name could break.
        crate::state::provisioner::redshift_snapshot_copy_grants::REDSHIFT_SNAPSHOT_COPY_GRANT => {
            rules(63, Characters::LowercaseAlphanumeric)
        }
        // Amazon Redshift `CreateEventSubscription.SubscriptionName`: "Cannot be null, empty, or
        // blank", "Must contain from 1 to 255 alphanumeric characters or hyphens", "First
        // character must be a letter", "Cannot end with a hyphen or contain two consecutive
        // hyphens" (that member's own doc) — Redshift's model carries no `@length` for it. That
        // member states no case folding, so a generated name is held as generated and only the
        // LENGTH is a bound one could break, for the reason the grant's entry above records.
        crate::state::provisioner::redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon Redshift `CreateSnapshotSchedule.ScheduleIdentifier`: "A unique identifier for a
        // snapshot schedule. Only alphanumeric characters are allowed for the identifier" (that
        // member's own doc) — Redshift's model carries no `@length` for it, and that service's
        // own schedule identifiers carry hyphens, which a generated name is otherwise built from.
        // No case folding is documented, so a generated name is held as generated and only the
        // LENGTH is a bound one could break, at the length every named resource of this service
        // is bounded at.
        crate::state::provisioner::redshift_snapshot_schedules::REDSHIFT_SNAPSHOT_SCHEDULE => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon Redshift `CreateClusterSnapshot.SnapshotIdentifier`: "Must contain from 1 to 255
        // alphanumeric characters or hyphens", "First character must be a letter", "Cannot end
        // with a hyphen or contain two consecutive hyphens" (that member's own doc) — Redshift's
        // model carries no `@length` for it. That member states no case folding, so a generated
        // name is held as generated and only the LENGTH is a bound one could break, for the
        // reason the snapshot copy grant's entry above records.
        crate::state::provisioner::redshift_cluster_snapshots::REDSHIFT_SNAPSHOT => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon EC2 `CreateSecurityGroup.GroupName`: "Up to 255 characters in length"
        // (Amazon EC2 API reference) — EC2's model carries no `@length` for it.
        EC2_SECURITY_GROUP => rules(255, Characters::AsGenerated),
        // AWS Glue `CreateJob.Name`: `NameString`, `@length(min: 1, max: 255)` with pattern
        // `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$` (AWS Glue's own
        // Smithy model), which a generated name is already inside — every character one is
        // built from is printable — but may be longer than.
        "AWS::Glue::Job" => rules(255, Characters::AsGenerated),
        // The same `NameString` bound AWS Glue holds every entity of its own to:
        // `CreateDatabase.DatabaseInput$Name`, `CreateTable.TableInput$Name`,
        // `CreateCrawler.Name` and `CreateTrigger.Name` are all `@length(min: 1, max: 255)`
        // with that same printable pattern (AWS Glue's own Smithy model).
        GLUE_DATABASE | GLUE_TABLE | GLUE_CRAWLER => rules(255, Characters::AsGenerated),
        crate::state::provisioner::glue_triggers::GLUE_TRIGGER => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon EventBridge `PutRule.Name`: `RuleName`, `@length(min: 1, max: 64)` with
        // pattern `^[\.\-_A-Za-z0-9]+$` (EventBridge's own Smithy model), which a
        // generated name is already inside but may be longer than.
        EVENTS_RULE => rules(64, Characters::AsGenerated),
        // The same service's `CreateConnection.Name` (`ConnectionName`),
        // `CreateApiDestination.Name` (`ApiDestinationName`) and `CreateEndpoint.Name`
        // (`EndpointName`): each `@length(min: 1, max: 64)` with that same
        // `^[\.\-_A-Za-z0-9]+$` pattern (that model), so only the LENGTH is a bound a
        // generated name could break.
        EVENTS_CONNECTION | EVENTS_API_DESTINATION | EVENTS_ENDPOINT => {
            rules(64, Characters::AsGenerated)
        }
        // ...and its `CreateArchive.ArchiveName` (`ArchiveName`), which is the shorter
        // `@length(min: 1, max: 48)` under the same pattern.
        EVENTS_ARCHIVE => rules(48, Characters::AsGenerated),
        // Systems Manager `PutParameter.Name`: `PSParameterName`,
        // `@length(min: 1, max: 2048)` (the SSM model's own bound).
        SSM_PARAMETER => rules(2048, Characters::AsGenerated),
        // Systems Manager `CreateDocument.Name`: `DocumentName`, pattern
        // `^[a-zA-Z0-9_\-.]{3,128}$` (that same model), which admits the letters, digits and
        // hyphens a generated name is built from but is shorter than one may be.
        crate::state::provisioner::ssm_documents::SSM_DOCUMENT => {
            rules(128, Characters::AsGenerated)
        }
        // EventBridge Scheduler `CreateScheduleGroup.Name` (`ScheduleGroupName`) and
        // `CreateSchedule.Name` (`Name`): each `@length(min: 1, max: 64)` with pattern
        // `^[0-9a-zA-Z-_.]+$` (that service's own Smithy model), which a generated name is
        // already inside but may be longer than.
        SCHEDULER_SCHEDULE_GROUP | SCHEDULER_SCHEDULE => rules(64, Characters::AsGenerated),
        // Amazon Cognito `CreateGroup.GroupName`: `GroupNameType`,
        // `@length(min: 1, max: 128)` with pattern `^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$`
        // (cognito-idp's own Smithy model), which a generated name is already inside —
        // letters, digits and the hyphen are all admitted — but may be longer than.
        COGNITO_USER_POOL_GROUP => rules(128, Characters::AsGenerated),
        // Amazon Cognito `CreateUserPool.PoolName`: `UserPoolNameType`,
        // `@length(min: 1, max: 128)` with pattern `^[\w\s+=,.@-]+$` (cognito-idp's own
        // Smithy model), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than.
        COGNITO_USER_POOL => rules(128, Characters::AsGenerated),
        // The same service's `CreateIdentityProvider.ProviderName`: `ProviderNameTypeV2`,
        // `@length(min: 1, max: 32)` (that same model) — the tightest of the three, and one a
        // generated name would otherwise break.
        COGNITO_USER_POOL_IDENTITY_PROVIDER => rules(32, Characters::AsGenerated),
        // The same service's `CreateUserPoolDomain.Domain`: `DomainType`,
        // `@length(min: 1, max: 63)` with pattern `^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$`
        // (that same model) — a DNS label, so a generated name has to be reduced to the
        // lowercase alphanumerics and hyphens it admits as well as fitted to its length.
        COGNITO_USER_POOL_DOMAIN => rules(63, Characters::LowercaseAlphanumeric),
        // The same service's `CreateResourceServer.Identifier`:
        // `ResourceServerIdentifierType`, `@length(min: 1, max: 256)` with pattern
        // `^[\x21\x23-\x5B\x5D-\x7E]+$` (that same model), which a generated name is already
        // inside — every character one is built from is printable and is neither a quotation
        // mark nor a backslash — but may be longer than.
        COGNITO_USER_POOL_RESOURCE_SERVER => rules(256, Characters::AsGenerated),
        // The same service's `AdminCreateUser.Username`: `UsernameType`,
        // `@length(min: 1, max: 128)` with pattern `^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$` (that
        // same model) — the bound a group's name is held to, and a set a generated name is
        // already inside.
        COGNITO_USER_POOL_USER => rules(128, Characters::AsGenerated),
        // Elastic Beanstalk `CreateApplication.ApplicationName` (`ApplicationName`),
        // `CreateApplicationVersion.VersionLabel` (`VersionLabel`) and
        // `CreateConfigurationTemplate.TemplateName` (`ConfigurationTemplateName`): each
        // `@length(min: 1, max: 100)` in that service's own Smithy model.
        ELASTIC_BEANSTALK_APPLICATION
        | ELASTIC_BEANSTALK_APPLICATION_VERSION
        | ELASTIC_BEANSTALK_CONFIGURATION_TEMPLATE => rules(100, Characters::AsGenerated),
        // CodeDeploy `CreateApplication.applicationName` (`ApplicationName`),
        // `CreateDeploymentGroup.deploymentGroupName` (`DeploymentGroupName`) and
        // `CreateDeploymentConfig.deploymentConfigName` (`DeploymentConfigName`): each
        // `@length(min: 1, max: 100)` with pattern `^[A-Za-z0-9+=,.@_-]*$` (CodeDeploy's own
        // Smithy model), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than.
        CODEDEPLOY_APPLICATION | CODEDEPLOY_DEPLOYMENT_GROUP | CODEDEPLOY_DEPLOYMENT_CONFIG => {
            rules(100, Characters::AsGenerated)
        }
        // Elastic Beanstalk `CreateEnvironment.EnvironmentName`: `EnvironmentName`,
        // `@length(min: 4, max: 40)` (that service's own Smithy model) — the tightest
        // bound of the three, and one a generated name would otherwise break.
        ELASTIC_BEANSTALK_ENVIRONMENT => rules(40, Characters::AsGenerated),
        // Amazon MSK `CreateCluster.clusterName` and `CreateClusterV2.clusterName`:
        // `__stringMin1Max64`, `@length(min: 1, max: 64)` (that service's own Smithy
        // model), which a generated name is already inside but may be longer than.
        MSK_CLUSTER | MSK_SERVERLESS_CLUSTER => rules(64, Characters::AsGenerated),
        // Amazon MSK `CreateConfiguration.name`: that service admits a configuration name of
        // 1 to 128 characters built from ASCII alphanumerics and `.`, `_` and `-`
        // (`crate::state::provisioner::MSK_CONFIGURATION_NAME_LENGTH` records where the bound
        // is read from), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than.
        MSK_CONFIGURATION => rules(
            crate::state::provisioner::MSK_CONFIGURATION_NAME_LENGTH,
            Characters::AsGenerated,
        ),
        // AWS Backup `CreateBackupVault.BackupVaultName`: `BackupVaultName`, pattern
        // `^[a-zA-Z0-9\-\_]{2,50}$` (that service's own Smithy model), which admits the
        // letters, digits and hyphens a generated name is built from but is shorter than
        // one may be.
        BACKUP_VAULT => rules(50, Characters::AsGenerated),
        // AWS Backup `CreateLogicallyAirGappedBackupVault.BackupVaultName`: the same
        // `BackupVaultName` pattern `^[a-zA-Z0-9\-\_]{2,50}$` (that service's own Smithy
        // model), which admits the letters, digits and hyphens a generated name is built from
        // but is shorter than one may be.
        crate::state::provisioner::backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT => {
            rules(50, Characters::AsGenerated)
        }
        // AWS Backup `CreateReportPlan.ReportPlanName`: `ReportPlanName`,
        // `@length(min: 1, max: 256)` with pattern `^[a-zA-Z][_a-zA-Z0-9]*$` (that service's own
        // Smithy model), which admits NO HYPHEN at all — so a generated
        // `<stack>-<logical id>-<unique id>` has to be fitted to the alphanumeric-and-underscore
        // set that member takes.
        crate::state::provisioner::backup_resources::BACKUP_REPORT_PLAN => {
            rules(256, Characters::AlphanumericUnderscore)
        }
        // AWS Backup `CreateTieringConfiguration`'s `TieringConfigurationName`, pattern
        // `^[a-zA-Z0-9_]{1,200}$` (that service's own Smithy model), which admits no hyphen
        // either and bounds the name at 200.
        crate::state::provisioner::backup_resources::BACKUP_TIERING_CONFIGURATION => {
            rules(200, Characters::AlphanumericUnderscore)
        }
        // AWS Backup `CreateRestoreTestingPlan`'s `RestoreTestingPlanName`: that name "must
        // consist of only alphanumeric characters and underscores"
        // (`RestoreTestingPlanForCreate$RestoreTestingPlanName`'s own documentation) and its
        // "maximum length is 50" (`CreateRestoreTestingPlanOutput$RestoreTestingPlanName`'s),
        // so it admits no hyphen either.
        crate::state::provisioner::backup_resources::BACKUP_RESTORE_TESTING_PLAN => {
            rules(50, Characters::AlphanumericUnderscore)
        }
        // Amazon MQ `CreateBroker.BrokerName`: that member's own rule is "1-50 characters
        // long, must contain only letters, numbers, dashes, and underscores" (`BrokerName`,
        // Amazon MQ's own Smithy model) — a generated name is already inside that character
        // set, since letters, digits and the hyphen are all admitted, but may be longer
        // than the bound.
        MQ_BROKER => rules(50, Characters::AsGenerated),
        // Amazon MQ `CreateConfiguration.Name`: that member's own rule is "can contain only
        // alphanumeric characters, dashes, periods, underscores, and tildes (- . _ ~)" and
        // "must be 1-150 characters long" (`CreateConfigurationRequest$Name`, Amazon MQ's own
        // Smithy model) — a generated name is already inside that character set, since
        // letters, digits and the hyphen are all admitted, but may be longer than the bound.
        MQ_CONFIGURATION => rules(
            crate::state::provisioner::MQ_CONFIGURATION_NAME_LENGTH,
            Characters::AsGenerated,
        ),
        // Amazon OpenSearch Service `CreateDomain.DomainName`: `DomainName`,
        // `@length(min: 3, max: 28)` with pattern `^[a-z][a-z0-9\-]+$` (that service's own
        // Smithy model), which admits no upper case and no character a generated name
        // carries beyond letters, digits and the hyphen.
        OPENSEARCH_DOMAIN => rules(28, Characters::LowercaseAlphanumeric),
        // Amazon MWAA `CreateEnvironment.Name`: `EnvironmentName`,
        // `@length(min: 1, max: 80)` with pattern `^[a-zA-Z][0-9a-zA-Z-_]*$` (that service's
        // own Smithy model), which a generated name is already inside — letters, digits and
        // the hyphen are all admitted, and it starts with a letter because a stack name does
        // — but may be longer than.
        MWAA_ENVIRONMENT => rules(80, Characters::AsGenerated),
        // Amazon EMR Serverless `CreateApplication.name`: `ApplicationName`,
        // `@length(min: 1, max: 64)` with pattern `^[A-Za-z0-9._/#-]+$` (that service's own
        // Smithy model), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than the bound.
        crate::state::provisioner::emr_serverless_applications::EMRSERVERLESS_APPLICATION => {
            rules(64, Characters::AsGenerated)
        }
        // Amazon Kinesis Video Streams `CreateStream.StreamName` (`StreamName`) and
        // `CreateSignalingChannel.ChannelName` (`ChannelName`): each `@length(min: 1, max: 256)`
        // with pattern `^[a-zA-Z0-9_.-]+$` (that service's own Smithy model), which admits every
        // character a generated name carries — letters, digits and the hyphen — and bounds it at
        // 256.
        KINESISVIDEO_STREAM | KINESISVIDEO_SIGNALING_CHANNEL => {
            rules(256, Characters::AsGenerated)
        }
        // CloudWatch Application Signals `CreateServiceLevelObjective.Name`:
        // `ServiceLevelObjectiveName`, pattern
        // `^[0-9A-Za-z][-._0-9A-Za-z ]{0,126}[0-9A-Za-z]$` (that service's own Smithy model),
        // which admits every character a generated name carries — letters, digits and the
        // hyphen — and bounds it at 128.
        APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE => rules(128, Characters::AsGenerated),
        // Amazon Connect Customer Profiles `CreateDomain.DomainName`: `name`,
        // `@length(min: 1, max: 64)` with pattern `^[a-zA-Z0-9_-]+$` (that service's own
        // Smithy model), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than.
        CUSTOMER_PROFILES_DOMAIN => rules(64, Characters::AsGenerated),
        // Amazon Connect Cases `CreateDomain.name` (`DomainName`) and
        // `CreateTemplate.name` (`TemplateName`): each `@length(min: 1, max: 100)` with
        // pattern `^.*[\S]$` (that service's own Smithy model), which a generated name is
        // already inside — it ends in a character that is not whitespace — but may be longer
        // than. (A case and a related item declare no name at all, so neither has a rule here.)
        crate::state::provisioner::cases_resources::CASES_DOMAIN
        | crate::state::provisioner::cases_resources::CASES_TEMPLATE => {
            rules(100, Characters::AsGenerated)
        }
        // Amplify UI Builder `CreateComponent.componentToCreate.name` (`ComponentName`),
        // `CreateForm.formToCreate.name` (`FormName`) and `CreateTheme.themeToCreate.name`
        // (`ThemeName`): each `@length(min: 1, max: 255)` with no pattern (that service's own
        // Smithy model), so a generated name is already inside the characters they admit but
        // may be longer than the bound.
        AMPLIFYUIBUILDER_COMPONENT | AMPLIFYUIBUILDER_FORM | AMPLIFYUIBUILDER_THEME => {
            rules(255, Characters::AsGenerated)
        }
        // AWS Amplify `CreateApp.name`: `Name`, `@length(min: 1, max: 255)` with pattern
        // `^(?s).+$` (that service's own Smithy model), which admits every character a
        // generated name carries but is shorter than one may be.
        AMPLIFY_APP => rules(255, Characters::AsGenerated),
        // AWS X-Ray `CreateSamplingRule.SamplingRule.RuleName`: `RuleName`,
        // `@length(min: 1, max: 32)` (X-Ray's own Smithy model), which a generated name is
        // already inside — letters, digits and the hyphen are all admitted — but is far
        // shorter than one may be.
        XRAY_SAMPLING_RULE => rules(32, Characters::AsGenerated),
        // AWS X-Ray `CreateGroup.GroupName`: `GroupName`, `@length(min: 1, max: 32)`
        // (X-Ray's own Smithy model) — the same bound a sampling rule's name carries, and
        // one a generated name is already inside the characters of but far longer than.
        XRAY_GROUP => rules(32, Characters::AsGenerated),
        // Amazon CloudWatch Synthetics `CreateCanary.Name`: `CanaryName`,
        // `@length(min: 1, max: 255)` with pattern `^[0-9a-z_\-]+$` (that service's own Smithy
        // model), which admits no upper case and no character a generated name carries beyond
        // lower-case letters, digits and the hyphen.
        crate::state::provisioner::synthetics_resources::SYNTHETICS_CANARY => {
            rules(255, Characters::LowercaseAlphanumeric)
        }
        // The same service's `CreateGroup.Name`: `GroupName`, `@length(min: 1, max: 64)` with
        // no pattern — a group name "can include any Unicode characters" — so a generated name
        // is already inside the characters it admits but may be longer than the bound.
        crate::state::provisioner::synthetics_resources::SYNTHETICS_GROUP => {
            rules(64, Characters::AsGenerated)
        }
        // Every EC2 Image Builder create takes the resource's name as `ResourceName`,
        // `^[-_A-Za-z-0-9][-_A-Za-z0-9 ]{1,126}[-_A-Za-z-0-9]$` (that service's own Smithy
        // model), which a generated name is already inside — letters, digits and the hyphen are
        // all admitted, at either edge too — but may be longer than the 128 characters it
        // bounds one at.
        crate::state::provisioner::imagebuilder_resources::IMAGEBUILDER_COMPONENT
        | crate::state::provisioner::imagebuilder_resources::IMAGEBUILDER_CONTAINER_RECIPE
        | crate::state::provisioner::imagebuilder_resources::IMAGEBUILDER_DISTRIBUTION_CONFIGURATION
        | crate::state::provisioner::imagebuilder_resources::IMAGEBUILDER_IMAGE_PIPELINE
        | crate::state::provisioner::imagebuilder_resources::IMAGEBUILDER_INFRASTRUCTURE_CONFIGURATION => {
            rules(128, Characters::AsGenerated)
        }
        // Amazon Location Service `CreateGeofenceCollection.CollectionName`,
        // `CreateMap.MapName`, `CreatePlaceIndex.IndexName`,
        // `CreateRouteCalculator.CalculatorName`, `CreateTracker.TrackerName` and
        // `CreateKey.KeyName`: every one of them the `ResourceName` shape,
        // `@length(min: 1, max: 100)` with pattern `^[-._\w]+$` (that service's own Smithy
        // model), which a generated name is already inside — letters, digits and the hyphen
        // are all admitted — but may be longer than.
        LOCATION_GEOFENCE_COLLECTION | LOCATION_MAP | LOCATION_PLACE_INDEX
        | LOCATION_ROUTE_CALCULATOR | LOCATION_TRACKER | LOCATION_API_KEY => {
            rules(100, Characters::AsGenerated)
        }
        // Neptune Analytics `CreateGraph.graphName` (`GraphName`) and
        // `CreateGraphSnapshot.snapshotName` (`SnapshotName`): each `@length(min: 1, max: 63)`
        // with pattern `^(?!g-)[a-z][a-z0-9]*(-[a-z0-9]+)*$` / `^(?!gs-)…` (that service's own
        // Smithy model), which admits no upper case, requires a leading letter and admits no
        // character a generated name carries beyond letters, digits and the hyphen.
        NEPTUNE_GRAPH_GRAPH | NEPTUNE_GRAPH_GRAPH_SNAPSHOT => {
            rules(63, Characters::LowercaseAlphanumeric)
        }
        // Amazon Redshift Serverless `CreateNamespace.namespaceName` (`NamespaceName`) and
        // `CreateWorkgroup.workgroupName` (`WorkgroupName`): each `@length(min: 3, max: 64)`
        // with pattern `^[a-z0-9-]+$` (that service's own Smithy model), which admits no upper
        // case and no character a generated name carries beyond letters, digits and the hyphen.
        // (A SNAPSHOT's name is a plain `String` on that service's own `CreateSnapshot`, with
        // neither bound nor pattern, so a generated name needs no fitting at all.)
        crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE
        | crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP => {
            rules(64, Characters::LowercaseAlphanumeric)
        }
        // Amazon AppFlow `CreateConnectorProfile.connectorProfileName`: `ConnectorProfileName`,
        // `@length(min: 0, max: 256)` with pattern `^[\w/!@#+=.-]+$` (that service's own Smithy
        // model), which a generated name is already inside — letters, digits, the underscore
        // and the hyphen are all admitted — but may be longer than.
        crate::state::provisioner::appflow_connector_profiles::APPFLOW_CONNECTOR_PROFILE => {
            rules(256, Characters::AsGenerated)
        }
        // Amazon AppFlow `CreateFlow.flowName`: `FlowName`, `@length(min: 0, max: 256)` with
        // pattern `^[a-zA-Z0-9][\w!@#.-]+$` (that service's own Smithy model), which requires a
        // leading letter or digit — which a generated name, opening with the stack name, already
        // has — and admits no character a generated name carries beyond letters, digits, the
        // underscore and the hyphen, but may be shorter than one.
        crate::state::provisioner::appflow_flows::APPFLOW_FLOW => {
            rules(256, Characters::AsGenerated)
        }
        // Amazon AppFlow `RegisterConnector.connectorLabel`: `ConnectorLabel`, the same
        // `@length(min: 0, max: 256)` and pattern `^[a-zA-Z0-9][\w!@#.-]+$` as the flow name
        // above (that service's own Smithy model), so a generated name is already inside the set
        // but may be longer than the bound.
        crate::state::provisioner::appflow_connectors::APPFLOW_CONNECTOR => {
            rules(256, Characters::AsGenerated)
        }
        // Amazon AppIntegrations `CreateDataIntegration.Name`: `Name`,
        // `@length(min: 1, max: 255)` with pattern `^[a-zA-Z0-9\/\._\-]+$` (that service's own
        // Smithy model), which a generated name is already inside — letters, digits and the
        // hyphen are all admitted — but may be longer than.
        crate::state::provisioner::appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION => {
            rules(255, Characters::AsGenerated)
        }
        // Amazon AppIntegrations `CreateEventIntegration.Name`: `Name`,
        // `@length(min: 1, max: 255)` with pattern `^[a-zA-Z0-9\/\._\-]+$` (that service's own
        // Smithy model), the same bound and set as the data integration's name above — so a
        // generated name is already inside it but may be longer. (An APPLICATION's name needs no
        // fitting: the application is addressed by the ARN that service minted, so the name a
        // declaration states is carried as it stands.)
        crate::state::provisioner::appintegrations_resources::APPINTEGRATIONS_EVENT_INTEGRATION => {
            rules(255, Characters::AsGenerated)
        }
        // AWS Auto Scaling `CreateScalingPlan.ScalingPlanName`: `ScalingPlanName`,
        // `@length(min: 1, max: 128)` with pattern `^[\p{Print}&&[^|:/]]+$` (that service's own
        // Smithy model) — "names cannot contain vertical bars, colons, or forward slashes", none
        // of which a generated name carries, so it is already inside the set but may be longer
        // than the bound.
        crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN => {
            rules(128, Characters::AsGenerated)
        }
        _ => None,
    }
}

/// The physical name CloudFormation generates for a resource the template does not name:
/// `<stack name>-<logical id>-<unique id>`, fitted to the naming rules of the service that
/// owns the type ([`naming_rules`]).
///
/// That is the form CloudFormation ITSELF names a resource under. A type whose own resource
/// PROVIDER mints the name takes that provider's form instead — `CFN-<logical id>-<unique id>`,
/// carrying no stack name ([`provider_generated_prefix`], [`provider_generated_name`]) — so the
/// identifier the resource reports is the one the service that owns it really holds.
///
/// The unique segment is derived from the stack id and the logical id rather than drawn
/// fresh, so it is stable across reads and across a later update of the same stack — the
/// physical id of a resource that was not replaced does not change. It is also what keeps
/// two resources of one stack (and two stacks of one name) apart, so it is never what the
/// fitting gives up: the stack name and the logical id are what lose characters, and they
/// lose them from the FULL logical id and stack name the unique segment was derived from,
/// so two resources whose shortened segments coincide still carry different names.
///
/// A type's minimum name length needs nothing here: the unique segment alone is
/// [`GENERATED_NAME_DIGEST_CHARS`] characters, longer than any of the minimums in
/// [`naming_rules`] (3 for a bucket or a table, 2 for a repository), and it is kept whole.
///
/// `suffix` is what the owning service requires on the name of the variant the declaration
/// asked for ([`required_name_suffix`]). It is part of the name, so the limit is fitted
/// around it, and it is appended after the character set is applied — a suffix the owning
/// service publishes is spelled the way that service spells it.
pub(super) fn generated_name(
    resource_type: &str,
    logical_id: &str,
    scope: StackScope<'_>,
    suffix: &str,
) -> String {
    let rules = naming_rules(resource_type);
    // A type whose own resource PROVIDER mints the name reports that provider's form instead
    // of CloudFormation's stack-scoped one ([`provider_generated_prefix`]).
    if let Some(prefix) = provider_generated_prefix(resource_type) {
        return provider_generated_name(prefix, logical_id, scope, suffix, rules);
    }
    let unique = derived_digits(
        scope.stack_id,
        logical_id,
        GENERATED_NAME_DIGEST_CHARS,
        Alphabet::Upper,
    );
    // ...and a type whose minted name FITS the two into a budget of its own takes that form
    // ([`minted_name_budget`]), whatever the stack name and the logical id are long.
    if let Some(budget) = minted_name_budget(resource_type) {
        return segmented_minted_name(budget, logical_id, scope, &unique, suffix, rules);
    }
    let Some(rules) = rules else {
        return format!("{}-{logical_id}-{unique}{suffix}", scope.stack_name);
    };
    // The characters the limit leaves for the generated name itself, the required suffix
    // taken off it first.
    let limit = rules.max_characters.saturating_sub(suffix.chars().count());
    // The room the stack name and the logical id have BETWEEN them: that limit, less the
    // unique segment and the two hyphens that join the three segments.
    let room = limit.saturating_sub(unique.chars().count() + GENERATED_NAME_SEPARATORS);
    let name = if room < 2 {
        // No owning service publishes a limit with no room for both segments; the unique
        // segment is what keeps the name unique, so it is what a limit that small leaves.
        unique.chars().take(limit).collect()
    } else {
        let (stack_name, shortened) = shortened_to(scope.stack_name, logical_id, room);
        format!("{stack_name}-{shortened}-{unique}")
    };
    format!("{}{suffix}", within(name, rules.characters))
}

/// The two hyphens that join the three segments of a [`generated_name`].
pub(super) const GENERATED_NAME_SEPARATORS: usize = 2;

/// The identifier CloudFormation ISSUES a resource of a type it serves itself, or `None` for a
/// type whose resource an owning service creates.
///
/// `<stack name>-<logical id>-<unique id>` is the name CloudFormation generates for a resource
/// an owning service is asked to CREATE under a name the declaration did not state
/// ([`generated_name`]). A type CloudFormation serves ITSELF
/// ([`crate::state::resource_types::BUILT_IN_RESOURCE_TYPES`]) is not that case: no service is
/// asked for anything, nothing is named, and the record stands for no resource outside the
/// stack — so what such a resource reports as its physical id is an identifier CloudFormation
/// itself issues, opaque and in no relation to the stack's or the resource's names. The inert
/// version report an `AWS::CDK::Metadata` declaration IS is one of them.
///
/// The form is the one every identifier this service mints carries — 8-4-4-4-12 lowercase
/// hexadecimal ([`crate::state::identifiers`]) — and the digits are DERIVED from the stack's own
/// id and the resource's logical id rather than drawn fresh ([`derived_digits`]), so the id is
/// stable across reads and across a later deployment of the same declaration, and two records of
/// one stack never carry the same one.
///
/// The wait condition handle — the other type CloudFormation deploys without calling any owning
/// service — is an ADDRESS rather than a record: its physical id is the pre-signed URL a client
/// signals it at, which only the deployment can publish because only it can reach this
/// emulator's own endpoint ([`crate::state::provisioning::wait_condition_handle`]).
pub(super) fn issued_record_identity(
    resource_type: &str,
    logical_id: &str,
    scope: StackScope<'_>,
) -> Option<String> {
    if !crate::state::resource_types::BUILT_IN_RESOURCE_TYPES.contains(&resource_type) {
        return None;
    }
    let digits = derived_digits(
        scope.stack_id,
        logical_id,
        ISSUED_IDENTITY_DIGEST_CHARS,
        Alphabet::Lower,
    );
    Some(format!(
        "{}-{}-{}-{}-{}",
        &digits[0..8],
        &digits[8..12],
        &digits[12..16],
        &digits[16..20],
        &digits[20..32],
    ))
}

/// How many hexadecimal characters an [`issued_record_identity`] is built from: the 32 of a
/// 128-bit identifier, which the 8-4-4-4-12 grouping lays out.
const ISSUED_IDENTITY_DIGEST_CHARS: usize = 32;

/// How many characters the stack name and the logical id SHARE BETWEEN THEM in the name
/// CloudFormation mints for a resource of `resource_type`, or `None` for a type whose minted
/// name carries both in full ([`generated_name`]).
///
/// `<stack name>-<logical id>-<unique id>` is the form CloudFormation documents for itself, and
/// most types take it. A few are minted from SHORTENED segments instead, whatever the two are
/// long: the name is FITTED to a budget the two segments share, each keeping as much of itself
/// as that allows ([`minted_segments`]), so the same type's minted name carries more of the
/// stack name where the logical id is short and less where it is long.
///
/// Two types' own recorded minted names show that budget, and show it as a budget rather than as
/// a pair of fixed widths, since the two split it differently — both in the behavioral corpus
/// `simparity-behavioral-aws-v1`:
///
/// * an `AWS::AutoScaling::ScheduledAction` of a stack whose name is longer than the budget and
///   whose logical id is longer than its share carries the stack name's first 6 characters and
///   the logical id's first 5 (check
///   `autoscaling__cloudformation.deploy-scheduled-action-name-minted-not-template-set`, whose
///   action resolves in Amazon EC2 Auto Scaling under exactly that form). That type's name is
///   one a declaration cannot state at all ([`super::read_only_properties`]), so the minted name
///   is the only name such a resource ever carries;
/// * an `AWS::ApiGateway::ApiKey` of such a stack whose logical id is SHORTER than its share
///   carries that logical id whole and the stack name's first 8 characters (check
///   `apigateway__cloudformation.cfn-apigw-apikey-without-name-gets-generated-name`, whose key
///   API Gateway reports under exactly that form) — 11 characters between the two either way,
///   which is [`MINTED_NAME_SHARED_CHARACTERS`].
///
/// Deliberately PARTIAL and fail-safe, as every per-type catalogue in this crate is: a type no
/// row names takes the full stack-scoped form. A row is added for a type whose own recorded
/// minted name shows it is fitted to that budget.
pub(super) fn minted_name_budget(resource_type: &str) -> Option<usize> {
    match resource_type {
        crate::state::provisioner::auto_scaling_group_children::AUTOSCALING_SCHEDULED_ACTION
        | APIGATEWAY_API_KEY => Some(MINTED_NAME_SHARED_CHARACTERS),
        _ => None,
    }
}

/// How many characters the stack name and the logical id share in such a minted name, read off
/// the recorded names [`minted_name_budget`] cites.
///
/// It is NOT a name-length limit of the owning services: each publishes a far wider bound for
/// the member such a resource is created under (an API Gateway api key's `name` admits 1024
/// characters, an Amazon EC2 Auto Scaling scheduled action's 255), and a limit a generated name
/// could break is fitted by [`naming_rules`] instead. It is what the resource PROVIDER of such a
/// type spends on the two names, so it is read off a recorded minted name per type rather than
/// derived.
const MINTED_NAME_SHARED_CHARACTERS: usize = 11;

/// The stack name's and the logical id's leading characters, each keeping as much of itself as
/// `budget` characters between them allow.
///
/// Where the two together are inside the budget both are kept WHOLE — nothing is cut that does
/// not have to be. Where they are not, the budget is split as evenly as the two need it: each
/// keeps at least its share of it, the LOGICAL id taking the smaller half of an odd budget (the
/// split the recorded names [`minted_name_budget`] cites show), and a segment shorter than its
/// share leaves the characters it does not use to the other.
///
/// A segment this CUT gives up a trailing hyphen too, for the reason [`shortened_to`] does: a
/// name carrying two hyphens together is one several owning services refuse.
fn minted_segments(stack_name: &str, logical_id: &str, budget: usize) -> (String, String) {
    let (stack_characters, logical_characters) =
        (stack_name.chars().count(), logical_id.chars().count());
    let cut = |segment: &str, characters: usize| -> String {
        if characters >= segment.chars().count() {
            return segment.to_string();
        }
        let shortened: String = segment.chars().take(characters).collect();
        shortened.trim_end_matches('-').to_string()
    };
    if stack_characters + logical_characters <= budget {
        return (stack_name.to_string(), logical_id.to_string());
    }
    // The logical id's own share: half the budget rounded DOWN, or whatever the stack name
    // leaves unused where that is more.
    let logical_kept = logical_characters.min(
        (budget / 2).max(budget.saturating_sub(stack_characters)),
    );
    let stack_kept = stack_characters.min(budget.saturating_sub(logical_kept));
    (cut(stack_name, stack_kept), cut(logical_id, logical_kept))
}

/// The stack name and the logical id fitted to `budget` characters between them, joined with the
/// unique segment: the name CloudFormation mints for a resource of a type whose minted name is
/// fitted to such a budget ([`minted_name_budget`]).
///
/// The unique segment is never what the budget gives up — it is what keeps two resources of one
/// stack, and two stacks of one name, apart — and it is derived from the FULL stack id and
/// logical id ([`generated_name`]), so two resources whose shortened segments coincide still
/// carry different names.
///
/// `suffix` is what the owning service requires on the name of the declared variant, and
/// `rules` the character set such a name is held to — both applied exactly as
/// [`generated_name`] applies them to the full form.
fn segmented_minted_name(
    budget: usize,
    logical_id: &str,
    scope: StackScope<'_>,
    unique: &str,
    suffix: &str,
    rules: Option<NameRules>,
) -> String {
    let (stack_segment, logical_segment) = minted_segments(scope.stack_name, logical_id, budget);
    let name = format!("{stack_segment}-{logical_segment}-{unique}");
    match rules {
        Some(rules) => format!("{}{suffix}", within(name, rules.characters)),
        None => format!("{name}{suffix}"),
    }
}

/// The prefix the RESOURCE PROVIDER of `resource_type` puts in front of the name it generates
/// for a resource the template does not name, or `None` for a type whose unnamed resource takes
/// CloudFormation's own stack-scoped form ([`generated_name`]).
///
/// Most types take that stack-scoped form, which is the one CloudFormation documents for itself
/// ("CloudFormation generates a unique physical ID and uses that ID for the resource name"). A
/// few are named by the type's own provider instead, which mints a name of ITS form: an
/// `AWS::SSM::Parameter` the template does not name is created under `CFN-<logical
/// id>-<unique segment>` — no stack name in it, and the provider's own prefix in front — which
/// is the form such a parameter is recorded under in the behavioral corpus
/// `simparity-behavioral-aws-v1` (check `cloudformation__sns__sqs__ssm.generated-resource-names-\
/// resolve-at-owning-service-and-release-on-delete`, whose unnamed parameter resolves at
/// Parameter Store under exactly that form).
///
/// Deliberately PARTIAL and fail-safe, as every per-type catalogue in this crate is: a type no
/// row names takes the stack-scoped form, which is what the majority of types take. A row is
/// added for a type whose own recorded generated name shows its provider's form.
fn provider_generated_prefix(resource_type: &str) -> Option<&'static str> {
    match resource_type {
        SSM_PARAMETER => Some(PROVIDER_GENERATED_NAME_PREFIX),
        _ => None,
    }
}

/// The prefix those providers' generated names open with: CloudFormation's own short name, which
/// is what says the resource was named by a deployment rather than by a client.
const PROVIDER_GENERATED_NAME_PREFIX: &str = "CFN-";

/// The alphabet the unique segment of a PROVIDER-generated name is drawn from: the mixed-case
/// alphanumerics such a name's suffix is recorded over, which is a wider alphabet than the
/// hexadecimal CloudFormation's own stack-scoped segment uses ([`Alphabet::Upper`]).
const PROVIDER_GENERATED_SUFFIX_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// `prefix` + the logical id + a unique segment: the name a type's own provider generates for a
/// resource the template does not name ([`provider_generated_prefix`]), fitted to the naming
/// rules of the service that owns the type.
///
/// The segment is [`GENERATED_NAME_DIGEST_CHARS`] characters drawn over
/// [`PROVIDER_GENERATED_SUFFIX_ALPHABET`] from the same derivation CloudFormation's own form uses
/// ([`derived_digits`] takes the same digest): it is a function of the stack id and the logical
/// id, so it is stable across reads and across a later update of the same stack, and two
/// resources of one stack — or two stacks of one name — never collide. It is never what the
/// fitting gives up; the logical id is what loses characters, and it loses them from the FULL id
/// the segment was derived from.
///
/// `suffix` is what the owning service requires on the name of the declared variant
/// ([`super::required_name_suffix`]), so the limit is fitted around it and it is appended after
/// the character set is applied — exactly as [`generated_name`] does with it.
fn provider_generated_name(
    prefix: &str,
    logical_id: &str,
    scope: StackScope<'_>,
    suffix: &str,
    rules: Option<NameRules>,
) -> String {
    let unique = derived_over(
        scope.stack_id,
        logical_id,
        GENERATED_NAME_DIGEST_CHARS,
        PROVIDER_GENERATED_SUFFIX_ALPHABET,
    );
    // The characters the limit leaves for the name itself, the required suffix taken off it
    // first; a type whose owning service publishes no bound leaves the name as built.
    let limit = rules
        .map_or(usize::MAX, |rules| rules.max_characters)
        .saturating_sub(suffix.chars().count());
    // ...and the room the logical id has inside it: that limit, less the prefix, the unique
    // segment and the one hyphen that joins the two.
    let room = limit.saturating_sub(prefix.chars().count() + unique.chars().count() + 1);
    let shortened: String = logical_id.chars().take(room).collect();
    let name = if shortened.is_empty() {
        // No owning service publishes a limit that small; the unique segment is what keeps the
        // name unique, so it is what such a limit leaves.
        format!("{prefix}{unique}")
    } else {
        format!("{prefix}{shortened}-{unique}")
    };
    match rules {
        Some(rules) => format!("{}{suffix}", within(name, rules.characters)),
        None => format!("{name}{suffix}"),
    }
}

/// `stack_name` and `logical_id` shortened to `room` characters between them, each keeping
/// as much of itself as that allows.
///
/// Characters come off whichever of the two is LONGER, so a long stack name does not eat
/// the room the logical id needs to stay recognisable and neither segment is spent while
/// the other still has more to give. `room` is at least 2, so each keeps at least its first
/// character.
///
/// A segment the shortening CUT gives up a trailing hyphen too: a stack name may carry one
/// (`[a-zA-Z][-a-zA-Z0-9]*`), and a cut landing just after it would otherwise put two
/// hyphens together in the name — which several owning services' names may not carry (an
/// Elastic Load Balancing name and an Amazon RDS identifier among them). A segment the
/// shortening did not touch is left exactly as it is, so a name that needed no fitting is
/// the name CloudFormation builds.
pub(super) fn shortened_to(stack_name: &str, logical_id: &str, room: usize) -> (String, String) {
    let mut stack: Vec<char> = stack_name.chars().collect();
    let mut logical: Vec<char> = logical_id.chars().collect();
    let (full_stack, full_logical) = (stack.len(), logical.len());
    while stack.len() + logical.len() > room {
        if stack.len() >= logical.len() {
            stack.pop();
        } else {
            logical.pop();
        }
    }
    let cut = |mut segment: Vec<char>, was: usize| -> String {
        if segment.len() < was {
            while segment.len() > 1 && segment.ends_with(&['-']) {
                segment.pop();
            }
        }
        segment.into_iter().collect()
    };
    (cut(stack, full_stack), cut(logical, full_logical))
}

/// `name` reduced to the characters `characters` admits.
///
/// Length is settled before this runs ([`generated_name`] fits the segments to the limit),
/// and nothing here lengthens a name: a character outside the set becomes one inside it,
/// and the edges are only trimmed.
pub(super) fn within(name: String, characters: Characters) -> String {
    match characters {
        Characters::AsGenerated => name,
        Characters::AlphanumericUnderscore => {
            // Letters, digits and the underscore, with every character outside the set —
            // the two hyphens that join a generated name's segments among them — replaced
            // by an underscore, which is in it, rather than dropped, so two names that
            // differ only in such a character cannot become one. A RUN of them becomes ONE
            // underscore, and the edges are trimmed, so the name carries no leading or
            // trailing separator either.
            let mut within_the_set = String::with_capacity(name.len());
            for character in name.chars() {
                if character.is_ascii_alphanumeric() {
                    within_the_set.push(character);
                } else if !within_the_set.ends_with('_') {
                    within_the_set.push('_');
                }
            }
            within_the_set.trim_matches('_').to_string()
        }
        Characters::LowercaseAlphanumeric => {
            // Lower case, with every character outside the set replaced by a hyphen —
            // which is in it — rather than dropped, so two names that differ only in such
            // a character cannot become one. A RUN of them becomes ONE hyphen, because a
            // repository name's pattern separates its alphanumeric groups by a single
            // separator, and the edges are trimmed to the alphanumeric both a bucket name
            // and a repository name have to begin and end with.
            let mut within_the_set = String::with_capacity(name.len());
            for character in name.chars().map(|character| character.to_ascii_lowercase()) {
                if character.is_ascii_lowercase() || character.is_ascii_digit() {
                    within_the_set.push(character);
                } else if !within_the_set.ends_with('-') {
                    within_the_set.push('-');
                }
            }
            within_the_set.trim_matches('-').to_string()
        }
    }
}

/// Which alphabet a derived identifier's digits are drawn from — the ONE thing the
/// identifier forms below differ in.
#[derive(Debug, Clone, Copy)]
pub(super) enum Alphabet {
    /// Lowercase hexadecimal, the alphabet of an EC2/Transfer id and a DNS label.
    Lower,
    /// Uppercase hexadecimal, the alphabet of CloudFormation's own generated name
    /// segment and of Amazon RDS's immutable resource ids.
    Upper,
}

/// `digits` characters derived from `salt` and `name`, in `alphabet`.
///
/// The ONE derivation every identifier this module has to invent is built on: a SHA-256
/// digest of `<salt>/<name>`, rendered as hexadecimal. It is a function of the resource's
/// own name — itself derived from the stack id and the logical id — so every identifier
/// built from it is stable across reads and across a later update of the same stack, and
/// two resources of one stack never collide. The `salt` keeps two identifiers OF ONE
/// resource (its endpoint label and its resource id, say) from being the same digits.
pub(super) fn derived_digits(salt: &str, name: &str, digits: usize, alphabet: Alphabet) -> String {
    let finished = salted_digest(salt, name);
    let digest = match alphabet {
        Alphabet::Lower => ::hex::encode(finished),
        Alphabet::Upper => ::hex::encode_upper(finished),
    };
    digest[..digits.min(digest.len())].to_string()
}

/// `digits` characters derived from `salt` and `name`, drawn from `alphabet`.
///
/// [`derived_digits`] renders the one digest as hexadecimal, which is the alphabet most
/// service-assigned identifiers are written over. A few are written over another one — a
/// CloudHSM cluster id is `cluster-` and eleven characters of `[2-7a-zA-Z]`, which carries no
/// `0`, `1`, `8` or `9` — so each byte of the SAME digest ([`salted_digest`], which both
/// derivations take it from) is folded into the alphabet that identifier's own pattern admits
/// instead, which keeps the value inside the form the owning service assigns while staying as
/// stable as every other derived identifier here.
///
/// An EMPTY alphabet draws nothing, which is the empty string rather than a division by zero.
pub(super) fn derived_over(salt: &str, name: &str, digits: usize, alphabet: &[u8]) -> String {
    if alphabet.is_empty() {
        return String::new();
    }
    salted_digest(salt, name)
        .into_iter()
        .take(digits)
        .map(|byte| char::from(alphabet[usize::from(byte) % alphabet.len()]))
        .collect()
}

/// The digest both derivations above are built on: SHA-256 over `<salt>/<name>`, in ONE place
/// so the two cannot come to hash different things.
fn salted_digest(salt: &str, name: &str) -> [u8; 32] {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b"/");
    hasher.update(name.as_bytes());
    hasher.finalize().into()
}

/// `digits` lowercase hexadecimal characters derived from `content` under `salt`.
///
/// [`derived_digits`] is the crate's ONE digest derivation; this is the name it is reached
/// under from outside this module, for the content hash a macro expansion puts on the
/// logical id of a resource that cannot be updated in place (see
/// [`super::sam`](crate::state::sam)).
pub(crate) fn content_digest(salt: &str, content: &str, digits: usize) -> String {
    derived_digits(salt, content, digits, Alphabet::Lower)
}

/// How many characters of the digest the unique segment of a [`generated_name`] carries.
///
/// Enough that two resources of one stack — and two stacks of one name — cannot collide,
/// and short enough to leave room for the stack name and the logical id inside a name an
/// owning service bounds (see [`naming_rules`]).
pub(super) const GENERATED_NAME_DIGEST_CHARS: usize = 12;

/// The name CloudFormation generates for the REPLACEMENT of a resource whose name it
/// generated itself: a name of the SAME generated form, carrying a unique segment of its own.
///
/// A generated name is stable across reads and across an update that does not recreate the
/// resource ([`generated_name`] derives it from the stack and the logical id), which is what
/// keeps the identifier of a resource that was not replaced where it is. A REPLACEMENT is the
/// other case: the resource being replaced still holds the name it was created under while the
/// replacement is created — and under an `UpdateReplacePolicy` of `Retain` it holds it for good
/// — and an owning service refuses a second resource under a name it already has (a security
/// group name is unique in its VPC, a bucket name worldwide). So the replacement is created
/// under a name of its own.
///
/// It is the UNIQUE SEGMENT of the name that moves, not a second segment that is appended to
/// it: a generated name is `<stem>-<unique>` ([`generated_name`], and the provider-generated
/// `CFN-<logical id>-<unique>` beside it), so the replacement of such a resource carries the
/// same stem with a new segment and is a name of the form CloudFormation generates rather than
/// one that grows a segment at every replacement. A name in force that carries no such segment
/// — nothing of this module generated it — takes the fresh one after it.
///
/// The segment is derived from the name in force and the declaration being deployed, so the
/// same deployment asked for twice names the same replacement — nothing here is drawn fresh per
/// call — while a further deployment that replaces the resource again names another. The result
/// is fitted to the owning service's own naming rules, exactly as the first generated name was:
/// the stem gives up the characters the fresh segment and its separator need.
pub fn replacement_name(resource_type: &str, name_in_force: &str, declared: &Value) -> String {
    // Drawn over the same alphabet and at the same width as the segment a generated name
    // carries, so the replacement's name is one of that form.
    let unique = derived_digits(
        name_in_force,
        &declared.to_string(),
        GENERATED_NAME_DIGEST_CHARS,
        Alphabet::Upper,
    );
    let rules = naming_rules(resource_type);
    let limit = rules.map_or(MAX_REPLACEMENT_NAME_CHARS, |rules| rules.max_characters);
    let room = limit.saturating_sub(unique.chars().count() + 1);
    let stem: String = generated_stem(name_in_force)
        .unwrap_or(name_in_force)
        .chars()
        .take(room)
        .collect();
    let name = format!("{stem}-{unique}");
    match rules {
        Some(rules) => within(name, rules.characters),
        None => name,
    }
}

/// Everything of `name` before the unique segment of a generated name, or `None` for a name
/// that carries no such segment.
///
/// A segment is one this module generated when it is the LAST one and carries exactly
/// [`GENERATED_NAME_DIGEST_CHARS`] alphanumeric characters — the width and the set
/// [`derived_digits`] draws over, in either case, since a name is fitted to the characters its
/// owning service admits ([`within`]) after the segment is drawn.
fn generated_stem(name: &str) -> Option<&str> {
    let (stem, unique) = name.rsplit_once('-')?;
    (!stem.is_empty()
        && unique.chars().count() == GENERATED_NAME_DIGEST_CHARS
        && unique.chars().all(|held| held.is_ascii_alphanumeric()))
    .then_some(stem)
}

/// The most characters a [`replacement_name`] carries for a type whose owning service
/// publishes no bound a generated name could break ([`naming_rules`]): the widest bound in
/// that catalogue, which every such name is already inside.
const MAX_REPLACEMENT_NAME_CHARS: usize = 255;

/// A service-generated identifier of the form `<prefix>-<digits hexadecimal characters>`.
///
/// Some resource types do not take a name from the template at all: the owning service
/// ASSIGNS the identifier, in a documented form (an AWS Transfer Family server is
/// `s-` + 17 hexadecimal characters, which is the `ServerId` pattern
/// `^s-([0-9a-f]{17})$` in Transfer's own Smithy model). CloudFormation's
/// `<stack name>-<logical id>-<unique id>` name is not such an identifier, so a resource
/// of one of those types reports an identifier of ITS form instead — see
/// [`derived_digits`] for why it is stable.
pub(in crate::state) fn generated_service_id(prefix: &str, name: &str, digits: usize) -> String {
    format!(
        "{prefix}-{}",
        derived_digits(prefix, name, digits, Alphabet::Lower)
    )
}

/// A service-assigned resource id of `digits` UPPERCASE characters after `prefix`.
///
/// Amazon RDS's immutable resource ids (`DbClusterResourceId`, `DbiResourceId`) are
/// published as `cluster-`/`db-` followed by 26 uppercase alphanumeric characters, which
/// is a different alphabet from [`generated_service_id`]'s lowercase hexadecimal; the
/// derivation is the same one.
pub(super) fn generated_upper_resource_id(prefix: &str, name: &str, digits: usize) -> String {
    format!(
        "{prefix}-{}",
        derived_digits(prefix, name, digits, Alphabet::Upper)
    )
}

/// A label of `digits` characters the OWNING SERVICE assigns inside an identifier of its
/// own, under `salt`.
///
/// Two kinds of published identifier carry one: the middle label of an Amazon RDS endpoint
/// DNS name (`<identifier>.cluster-<label>.<region>.rds.amazonaws.com`) and the suffix of a
/// Secrets Manager secret ARN (`:secret:<name>-<suffix>`). Each passes its own `salt`, so
/// one resource's endpoint label and ARN suffix are different digits.
pub(super) fn service_assigned_label(salt: &str, name: &str, digits: usize) -> String {
    derived_digits(salt, name, digits, Alphabet::Lower)
}

/// The port the database engine a DB cluster or DB instance declares listens on, or `None`
/// where the declaration does not say.
///
/// `AWS::RDS::DBCluster`/`AWS::RDS::DBInstance` publish `Endpoint.Port` as a return value:
/// the port a template DECLARES fixes it, and otherwise it is the declared engine's
/// documented default (Amazon RDS: "RDS for MySQL - 3306, RDS for PostgreSQL - 5432, RDS
/// for Oracle - 1521, RDS for SQL Server - 1433, RDS for Db2 - 50000"). The engine name is
/// the prefix the property's own value list uses (`aurora-postgresql`, `sqlserver-ee`), so
/// the family is matched on the prefix.
///
/// Both properties are evaluated through the template's intrinsics, exactly as
/// [`physical_name`] evaluates a declared name, so `Port: !Ref DBPort` is the port and
/// `Engine: !Ref EngineName` the engine. A declaration whose ENGINE cannot be resolved
/// yields NO port rather than one engine's default standing in for an unknown engine's.
pub(super) fn database_port(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> Option<String> {
    if let Some(port) = properties
        .get("Port")
        .and_then(|value| text(value, scope, 0, budget))
    {
        return Some(port);
    }
    let engine = properties
        .get("Engine")
        .and_then(|value| text(value, scope, 0, budget))?
        .to_ascii_lowercase();
    Some(
        if engine.contains("db2") {
            "50000"
        } else if engine.contains("sqlserver") {
            "1433"
        } else if engine.contains("oracle") {
            "1521"
        } else if engine.contains("postgres") {
            "5432"
        } else {
            // mysql, mariadb, aurora-mysql and the Aurora MySQL aliases.
            "3306"
        }
        .to_string(),
    )
}

/// The port an Amazon DocumentDB cluster or instance declares its engine listens on: the
/// port a template DECLARES fixes it, and otherwise it is the engine's documented default
/// ([`crate::state::provisioner::docdb_resources::DOCDB_DEFAULT_PORT`]).
///
/// The `AWS::DocDB::*` types publish no `Engine` property — their engine is the type's — so,
/// unlike [`database_port`], there is no declaration to read one out of and no case in which
/// the port is unknown. The declared value is evaluated through the template's intrinsics
/// exactly as that function evaluates one, so `Port: !Ref DBPort` is the port.
pub(super) fn docdb_port(properties: &Value, scope: &Scope<'_>, budget: &mut Budget) -> String {
    properties
        .get("Port")
        .and_then(|value| text(value, scope, 0, budget))
        .unwrap_or_else(|| {
            crate::state::provisioner::docdb_resources::DOCDB_DEFAULT_PORT.to_string()
        })
}

/// The port an Amazon Neptune cluster declares its engine listens on: the port a template
/// DECLARES fixes it, and otherwise it is the engine's documented default
/// ([`crate::state::provisioner::neptune_relational::NEPTUNE_DEFAULT_PORT`]).
///
/// `AWS::Neptune::DBCluster` states it in a `DBPort` property rather than under the API
/// member's own name
/// ([`crate::state::provisioner::neptune_relational::NEPTUNE_DB_PORT_PROPERTY`]), and the type
/// publishes no `Engine` property — its engine is the type's — so, unlike [`database_port`],
/// there is no declaration to read one out of and no case in which the port is unknown. The
/// declared value is evaluated through the template's intrinsics exactly as that function
/// evaluates one, so `DBPort: !Ref GraphPort` is the port.
pub(super) fn neptune_port(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> String {
    properties
        .get(crate::state::provisioner::neptune_relational::NEPTUNE_DB_PORT_PROPERTY)
        .and_then(|value| text(value, scope, 0, budget))
        .unwrap_or_else(|| {
            crate::state::provisioner::neptune_relational::NEPTUNE_DEFAULT_PORT.to_string()
        })
}

/// The property a resource type takes its NAME from when that property is neither the
/// type's last segment plus `Name` nor plain `Name`, which is what [`physical_name`]
/// reads by convention.
///
/// A CloudFormation resource type's name property is the name member of the API resource
/// it wraps, and a few APIs spell that member with the resource's full noun: the Bedrock
/// AgentCore control plane's `CreateAgentRuntime` takes `agentRuntimeName`, so
/// `AWS::BedrockAgentCore::Runtime` takes `AgentRuntimeName` — the type's last segment is
/// `Runtime`, so neither `RuntimeName` nor `Name` finds it. The same for
/// `AWS::ECR::PublicRepository`, whose property is `RepositoryName` ("The name to use for
/// the public repository") while the type's last segment is `PublicRepository`.
///
/// This is the OTHER HALF of the per-type catalogue [`return_values`] below keys: a type
/// whose name property is unconventional has to be registered here AND there. The two are
/// separate functions only because the name is needed BEFORE the return values are
/// computed from it ([`provision`] calls [`physical_name`] first), so they cannot share one
/// `match`; keep them adjacent, and fold both into one per-type descriptor returned by a
/// single lookup when this list grows enough to make that worth it.
pub(super) fn declared_name_property(resource_type: &str) -> Option<&'static str> {
    match resource_type {
        // IAM Access Analyzer's `CreateArchiveRule` takes the rule's own name as its `ruleName`
        // member — the name every call of that service on a rule addresses it by — so
        // `AWS::AccessAnalyzer::ArchiveRule` publishes `RuleName`, where the type's last
        // segment is `ArchiveRule`: neither `ArchiveRuleName` nor `Name` finds it, and a
        // generated `<stack>-<logical id>-<unique id>` would name no rule that service holds.
        // (The ANALYZER's own `AnalyzerName` IS the convention, its last segment being
        // `Analyzer`.)
        crate::state::provisioner::access_analyzer::ACCESSANALYZER_ARCHIVE_RULE => {
            Some(crate::state::provisioner::access_analyzer::RULE_NAME_PROPERTY)
        }
        // Amazon Athena's `CreatePreparedStatement` takes the statement's own name as its
        // `StatementName` member — the name every call of that service on a prepared statement
        // addresses it by, together with the workgroup that holds it — so
        // `AWS::Athena::PreparedStatement` publishes `StatementName`, where the type's last
        // segment is `PreparedStatement`: neither `PreparedStatementName` nor `Name` finds it,
        // and a generated `<stack>-<logical id>-<unique id>` would name no statement that
        // service holds. That name identifies the statement only WITHIN its workgroup
        // ([`super::name_scope_properties`]), and the pair of the two IS the resource's identity
        // ([`super::composite_identity_properties`]).
        crate::state::provisioning::athena_resources::ATHENA_PREPARED_STATEMENT => {
            Some("StatementName")
        }
        "AWS::BedrockAgentCore::Runtime" => Some("AgentRuntimeName"),
        // AWS Signer's `PutSigningProfile` takes the profile's own name as its `profileName`
        // member — the name every call of that service on a profile addresses it by — so
        // `AWS::Signer::SigningProfile` publishes `ProfileName`, where the type's last segment is
        // `SigningProfile`: neither `SigningProfileName` nor `Name` finds it, and a profile
        // created under a generated name would be addressed by no name the template states. The
        // name is what the create is MADE under; the identity in force afterwards is the ARN that
        // service minted ([`crate::state::provisioning::code_signing`], which
        // [`super::identity_is_service_assigned`] names the type for).
        crate::state::provisioning::code_signing::SIGNER_SIGNING_PROFILE => {
            Some(crate::state::provisioning::code_signing::PROFILE_NAME_PROPERTY)
        }
        // Amazon WorkSpaces' `CreateIpGroup` takes the group's own name as its `GroupName`
        // member, so `AWS::WorkSpaces::WorkspaceIpGroup` publishes `GroupName`, where the type's
        // last segment is `WorkspaceIpGroup`: neither `WorkspaceIpGroupName` nor `Name` finds it.
        // The name is what that create is MADE under — the identity in force afterwards is the
        // `GroupId` that service minted
        // ([`crate::state::provisioning::workspaces_resources`]) — and it is the value that
        // service holds its own uniqueness rule over, so a declaration stating it asks for the
        // group of that name.
        crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP => {
            Some(crate::state::provisioning::workspaces_resources::GROUP_NAME_PROPERTY)
        }
        // A MEDIA STREAM of a MediaConnect flow is named by its `MediaStreamName` — "a name that
        // helps you distinguish one media stream from another", the name
        // `RemoveFlowMediaStream` and `UpdateFlowMediaStream` address one WITHIN its flow by — so
        // `AWS::MediaConnect::FlowMediaStream` publishes that property, where the type's last
        // segment is `FlowMediaStream`: neither `FlowMediaStreamName` nor `Name` finds it, and a
        // generated `<stack>-<logical id>-<unique id>` would name no media stream of that flow.
        // The identity in force is the flow and that name joined, which is what the type's `Ref`
        // returns ([`crate::state::provisioning::mediaconnect_resources`]).
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_MEDIA_STREAM => {
            Some(crate::state::provisioning::mediaconnect_resources::MEDIA_STREAM_NAME_PROPERTY)
        }
        // An ACM ACME ENDPOINT is named by the `AcmeEndpointArn` its declaration may state:
        // that ARN is the endpoint's PRIMARY IDENTIFIER — the handle `DescribeAcmeEndpoint`,
        // `UpdateAcmeEndpoint` and `DeleteAcmeEndpoint` each address one by — and no other
        // property of the type identifies an endpoint, so a declaration that states it asks for
        // the endpoint that ARN belongs to. Reading it as the resource's name is what puts such
        // a declaration to the PRE-DEPLOYMENT EXISTENCE CHECK
        // ([`crate::state::early_validation`]): the identifier is the template's, so the stage
        // can read it back and refuse a deployment that would create a second endpoint under an
        // ARN ACM already holds one for. A declaration that states it nowhere names no endpoint
        // at all and takes the identity `CreateAcmeEndpoint` mints, which no naming rule
        // computes ([`super::identity_is_service_assigned`] names the type for that reason), and
        // the ARN reaches no member of any call ACM publishes for a create (the provisioner's
        // own `ACME_ENDPOINT_CREATE_MEMBERS` is the list of the members it does).
        crate::state::template::ACM_ACME_ENDPOINT => {
            Some(crate::state::provisioner::acm_resources::ACME_ENDPOINT_ARN)
        }
        // Amazon AppStream 2.0's `CreateDirectoryConfig` takes the directory's own fully
        // qualified name as its `DirectoryName` member — the name every call of that service on
        // a Directory Config object addresses it by — so
        // `AWS::AppStream::DirectoryConfig` publishes `DirectoryName`, where the type's last
        // segment is `DirectoryConfig`: neither `DirectoryConfigName` nor `Name` finds it, and
        // a generated `<stack>-<logical id>-<unique id>` would name no directory at all.
        crate::state::provisioner::appstream_estate::APPSTREAM_DIRECTORY_CONFIG => {
            Some(crate::state::provisioner::appstream_estate::DIRECTORY_NAME_PROPERTY)
        }
        // Amazon AppFlow's `RegisterConnector` takes the connector's own label as its
        // `connectorLabel` member — "the name of the connector[, which] is unique for each
        // ConnectorRegistration in your Amazon Web Services account", the handle
        // `DescribeConnector`, `UpdateConnectorRegistration` and `UnregisterConnector` each
        // address a registration by — so `AWS::AppFlow::Connector` publishes `ConnectorLabel`,
        // where the type's last segment is `Connector`: neither `ConnectorName` nor `Name` finds
        // it, and a generated `<stack>-<logical id>-<unique id>` would name no connector the
        // declaration asked for.
        crate::state::provisioner::appflow_connectors::APPFLOW_CONNECTOR => {
            Some(crate::state::provisioner::appflow_connectors::CONNECTOR_LABEL_PROPERTY)
        }
        // Amazon ECR's `CreateRepositoryCreationTemplate` takes the namespace the template
        // applies to as its `prefix` member — the handle every call of that registry on a
        // template addresses it by, and the type's primary identifier — so
        // `AWS::ECR::RepositoryCreationTemplate` publishes `Prefix`, where the type's last
        // segment is `RepositoryCreationTemplate`: neither `RepositoryCreationTemplateName` nor
        // `Name` finds it, and a generated `<stack>-<logical id>-<unique id>` would name a
        // namespace the declaration never asked for.
        crate::state::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE => {
            Some(crate::state::provisioner::ECR_TEMPLATE_PREFIX_PROPERTY)
        }
        // Amazon EC2 Auto Scaling's `PutScalingPolicy` takes the policy's own name as its
        // `PolicyName` member — "the name of the policy", the name `DescribePolicies`,
        // `ExecutePolicy` and `DeletePolicy` address a policy by beside the group that holds it
        // — so `AWS::AutoScaling::ScalingPolicy` publishes `PolicyName`, where the type's last
        // segment is `ScalingPolicy`: neither `ScalingPolicyName` nor `Name` finds it, and a
        // generated `<stack>-<logical id>-<unique id>` would name a policy the declaration did
        // not ask for. (The policy's IDENTITY is still the ARN that service mints, which is why
        // [`super::identity_is_service_assigned`] names the type; this is only the name the put
        // is made under, which is what every reference to the policy BY NAME reads.)
        crate::state::provisioner::auto_scaling_policies::AUTOSCALING_SCALING_POLICY => {
            Some("PolicyName")
        }
        // AWS Chatbot's `CreateCustomAction` takes the action's own name as its `ActionName`
        // member — "this name is included in the Amazon Resource Name (ARN)", which is the
        // handle every later call of that service on an action addresses it by — so
        // `AWS::Chatbot::CustomAction` publishes `ActionName`, where the type's last segment is
        // `CustomAction`: neither `CustomActionName` nor `Name` finds it, and a generated
        // `<stack>-<logical id>-<unique id>` would name no action that service holds (and would
        // break the alphabet the name publishes).
        crate::state::template::CHATBOT_CUSTOM_ACTION => Some("ActionName"),
        // AWS Backup's `CreateLogicallyAirGappedBackupVault` takes the vault's own name as its
        // `BackupVaultName` `@httpLabel` — the name every call of that service on a vault
        // addresses it by, whatever kind of vault it is — so
        // `AWS::Backup::LogicallyAirGappedBackupVault` publishes `BackupVaultName`, where the
        // type's last segment is `LogicallyAirGappedBackupVault`: neither
        // `LogicallyAirGappedBackupVaultName` nor `Name` finds it, and a generated
        // `<stack>-<logical id>-<unique id>` would name no vault that service holds.
        crate::state::provisioner::backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT => {
            Some("BackupVaultName")
        }        // The same control plane's `CreateConfigurationBundle` takes the bundle's own name as
        // its `bundleName` member — the name every version and every read of the bundle
        // reports it under — so `AWS::BedrockAgentCore::ConfigurationBundle` publishes
        // `BundleName`, where the type's last segment is `ConfigurationBundle`: neither
        // `ConfigurationBundleName` nor `Name` finds it. (`AWS::BedrockAgentCore::Dataset`'s
        // `DatasetName`, `::Evaluator`'s `EvaluatorName` and
        // `::OnlineEvaluationConfig`'s `OnlineEvaluationConfigName` ARE the convention, and
        // every other type of that family states a plain `Name`.)
        crate::state::provisioner::BEDROCK_AGENTCORE_CONFIGURATION_BUNDLE => Some("BundleName"),
        // Amazon Kinesis Data Streams takes a registered consumer's own name as
        // `RegisterStreamConsumer.ConsumerName` — the name that identifies one consumer inside
        // its stream — so `AWS::Kinesis::StreamConsumer` publishes `ConsumerName`, where the
        // type's last segment is `StreamConsumer`: neither `StreamConsumerName` nor `Name`
        // finds it. (A CHANNEL's `ChannelName` IS the convention, its last segment being
        // `Channel`.)
        KINESIS_STREAM_CONSUMER => Some("ConsumerName"),
        // An `AWS::Kinesis::ResourcePolicy` declares no name at all: the resource IS the
        // attachment of one policy to one stream or consumer, and every call on it carries the
        // ARN of that resource — so the `ResourceArn` its declaration states is what identifies
        // it, and a generated `<stack>-<logical id>-<unique id>` would name no attachment.
        KINESIS_RESOURCE_POLICY => {
            Some(crate::state::provisioner::kinesis_resources::RESOURCE_POLICY_ARN)
        }
        // An `AWS::MSK::ClusterPolicy` declares no name at all either: the resource IS the
        // attachment of one policy to one Amazon MSK cluster, and every call on it carries that
        // cluster's ARN — so the `ClusterArn` its declaration states is what identifies it (the
        // type's primary identifier, which is what its `Ref` returns), and a generated
        // `<stack>-<logical id>-<unique id>` would name no attachment.
        MSK_CLUSTER_POLICY => {
            Some(crate::state::provisioner::MSK_CLUSTER_POLICY_CLUSTER_ARN)
        }
        // AWS X-Ray's `PutResourcePolicy` takes the policy's own name as its `PolicyName`
        // member — "must be unique within a specific Amazon Web Services account", the name
        // every call of that service on a policy addresses it by — so
        // `AWS::XRay::ResourcePolicy` publishes `PolicyName`, where the type's last segment is
        // `ResourcePolicy`: neither `ResourcePolicyName` nor `Name` finds it. (A GROUP's
        // `GroupName` IS the convention, its last segment being `Group`.)
        crate::state::template::XRAY_RESOURCE_POLICY => Some("PolicyName"),
        // An `AWS::APS::ResourcePolicy` declares no name either: the resource IS the attachment
        // of one document to one Amazon Managed Service for Prometheus workspace, and every call
        // of that service on it carries that workspace's id — so the `WorkspaceArn` its
        // declaration states is what identifies it (the type's primary identifier, which is what
        // its `Ref` returns), and a generated `<stack>-<logical id>-<unique id>` would name no
        // attachment.
        crate::state::template::APS_RESOURCE_POLICY => {
            Some(crate::state::provisioner::aps_resources::APS_WORKSPACE_ARN_PROPERTY)
        }
        // Amazon Location Service spells each resource's name member with the resource's own
        // noun rather than with the CloudFormation type's last segment: `CreatePlaceIndex`
        // takes an `IndexName`, `CreateRouteCalculator` a `CalculatorName`,
        // `CreateGeofenceCollection` a `CollectionName` and `CreateKey` a `KeyName` — each
        // `@required`, each the handle every later call of that service takes, and each what
        // its type's `Ref` returns. The types' last segments are `PlaceIndex`,
        // `RouteCalculator`, `GeofenceCollection` and `APIKey`, so neither `PlaceIndexName`
        // nor `Name` finds any of them, and a generated `<stack>-<logical id>-<unique id>`
        // would name no resource the declaration asked for. (A MAP's `MapName` and a
        // TRACKER's `TrackerName` ARE the convention, their last segments being `Map` and
        // `Tracker`.)
        LOCATION_PLACE_INDEX => Some("IndexName"),
        LOCATION_ROUTE_CALCULATOR => Some("CalculatorName"),
        LOCATION_GEOFENCE_COLLECTION => Some("CollectionName"),
        LOCATION_API_KEY => Some("KeyName"),
        // Amazon GameLift Servers takes a game session queue's, a matchmaking rule set's and a
        // matchmaking configuration's own name as the plain `Name` member of each create — the
        // handle every call of that service on one takes, and what each type's `Ref` returns —
        // so each type publishes `Name`, where the types' last segments are
        // `GameSessionQueue`, `MatchmakingRuleSet` and `MatchmakingConfiguration`: the
        // convention would look for `GameSessionQueueName` first, and a generated
        // `<stack>-<logical id>-<unique id>` would name no resource that service holds. (A
        // custom LOCATION's `LocationName` IS the convention, its last segment being
        // `Location`; an ALIAS's and a FLEET's `Name` is only what the resource is CALLED,
        // since that service mints their identity.)
        GAMELIFT_GAME_SESSION_QUEUE
        | GAMELIFT_MATCHMAKING_RULE_SET
        | GAMELIFT_MATCHMAKING_CONFIGURATION => Some("Name"),
        // Amazon Bedrock Data Automation's `CreateDataAutomationProject` takes a `projectName`
        // and `CreateDataAutomationLibrary` a `libraryName`, so each type takes `ProjectName` /
        // `LibraryName`, where the types' last segments are `DataAutomationProject` and
        // `DataAutomationLibrary`: neither `DataAutomationProjectName` nor `Name` finds either,
        // and a generated `<stack>-<logical id>-<unique id>` would name no resource that service
        // holds. (A BLUEPRINT needs no row: its property is `BlueprintName`, which the
        // convention already finds.)
        BEDROCK_DATA_AUTOMATION_PROJECT => Some("ProjectName"),
        BEDROCK_DATA_AUTOMATION_LIBRARY => Some("LibraryName"),
        // Amazon Bedrock's `CreateInferenceProfile` takes an `inferenceProfileName`, so
        // `AWS::Bedrock::ApplicationInferenceProfile` takes `InferenceProfileName`, where the
        // type's last segment is `ApplicationInferenceProfile`: neither
        // `ApplicationInferenceProfileName` nor `Name` finds it.
        BEDROCK_APPLICATION_INFERENCE_PROFILE => Some("InferenceProfileName"),
        // The same service's `CreatePromptRouter` takes a `promptRouterName`, so
        // `AWS::Bedrock::IntelligentPromptRouter` takes `PromptRouterName`, where the type's
        // last segment is `IntelligentPromptRouter`: neither `IntelligentPromptRouterName` nor
        // `Name` finds it. (The name is what the router is CALLED; its identity is the ARN
        // that service mints, which is why [`super::identity_is_service_assigned`] names the
        // type. An `AWS::Bedrock::AutomatedReasoningPolicy` needs no row: its property is the
        // plain `Name`, which the convention already finds.)
        BEDROCK_INTELLIGENT_PROMPT_ROUTER => Some(BEDROCK_PROMPT_ROUTER_NAME_PROPERTY),
        // Each Amazon SES Mail Manager create takes the resource's own noun plus `Name` — an
        // `AddressListName`, an `ArchiveName`, a `RelayName`, a `RuleSetName`, a
        // `TrafficPolicyName` — and each type publishes that property, while the type's last
        // segment is `MailManager<Noun>`: neither `MailManagerAddressListName` nor `Name`
        // finds any of them. (The name is what the resource is CALLED; its identity is the
        // identifier that service mints, which is why
        // [`super::identity_is_service_assigned`] names all five.)
        SES_MAILMANAGER_ADDRESS_LIST => Some("AddressListName"),
        SES_MAILMANAGER_ARCHIVE => Some("ArchiveName"),
        SES_MAILMANAGER_RELAY => Some("RelayName"),
        SES_MAILMANAGER_RULE_SET => Some("RuleSetName"),
        SES_MAILMANAGER_TRAFFIC_POLICY => Some("TrafficPolicyName"),
        // Amazon RDS takes a cluster snapshot's own identifier as
        // `CreateDBClusterSnapshot.DBClusterSnapshotIdentifier` — the identifier this type's
        // `Ref` returns and every call on the snapshot takes — where the type's last segment
        // is `ClusterSnapshot`, so neither `ClusterSnapshotName`, `Name` nor
        // `ClusterSnapshotIdentifier` finds it.
        crate::state::provisioner::rds_snapshots::RDS_CLUSTER_SNAPSHOT => {
            Some("DBClusterSnapshotIdentifier")
        }
        // The same service's `CreateEventSubscription` takes a `SubscriptionName` — "the name of
        // the subscription", and "Ref returns the subscription name" — and the type publishes it,
        // so the name the template states is the subscription's. The type's last segment is
        // `EventSubscription`, so neither `EventSubscriptionName` nor `Name` finds it, and a
        // generated `<stack>-<logical id>-<unique id>` would name no subscription that service
        // holds.
        crate::state::provisioner::rds_event_subscriptions::RDS_EVENT_SUBSCRIPTION => {
            Some(crate::state::provisioner::rds_event_subscriptions::SUBSCRIPTION_NAME_MEMBER)
        }
        // Amazon DocumentDB's `AWS::DocDB::EventSubscription` publishes the same
        // `SubscriptionName` against the same call, with the same last segment, so it is read
        // through the same member — and Amazon Neptune's `AWS::Neptune::EventSubscription` is
        // the same document against the same call on that one front door.
        crate::state::provisioner::docdb_resources::DOCDB_EVENT_SUBSCRIPTION
        | crate::state::provisioner::neptune_relational::NEPTUNE_EVENT_SUBSCRIPTION => {
            Some(crate::state::provisioner::rds_event_subscriptions::SUBSCRIPTION_NAME_MEMBER)
        }
        // The same service's `PutResourcePolicy` identifies an ACCOUNT-scoped policy by its
        // `policyName` — "Ref returns the policy name" — so the type publishes `PolicyName`;
        // the type's last segment is `ResourcePolicy`, so neither `ResourcePolicyName` nor
        // `Name` finds it. That name is what the policy is PUT under and what every call on
        // one takes, so it is the physical id: a generated `<stack>-<logical id>-<unique id>`
        // would name no policy the declaration asked for.
        crate::state::provisioning::logs_resources::LOGS_RESOURCE_POLICY => Some("PolicyName"),
        // AWS Systems Manager identifies an account-level SERVICE SETTING by its `SettingId` —
        // "you can't create a new `SettingId`, but you can overwrite the default value" — and
        // the type publishes that id as its `Id` property, where the type's last segment is
        // `ServiceSetting`: neither `ServiceSettingName` nor `Name` finds it. That id is the
        // handle every call of that service on a setting takes, so it is the physical id: a
        // generated `<stack>-<logical id>-<unique id>` would name no setting that service holds
        // ([`crate::state::provisioner::ssm_service_settings`]).
        crate::state::provisioner::ssm_service_settings::SSM_SERVICE_SETTING => {
            Some(crate::state::provisioner::ssm_service_settings::SETTING_ID_PROPERTY)
        }
        // Amazon Application Recovery Controller identifies the managed resource a ZONAL
        // AUTOSHIFT CONFIGURATION is for by its `resourceIdentifier` — "the identifier is the
        // Amazon Resource Name (ARN) for the resource" — and the type publishes it as its
        // `ResourceIdentifier` property, where the type's last segment is
        // `ZonalAutoshiftConfiguration`: neither `ZonalAutoshiftConfigurationName` nor `Name`
        // finds it. That identifier is the handle every call of that service on the resource
        // takes, so it is the physical id: a generated `<stack>-<logical id>-<unique id>` would
        // name no resource ARC manages
        // ([`crate::state::provisioner::arc_zonal_shift`]).
        crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_ZONAL_AUTOSHIFT_CONFIGURATION => {
            Some(crate::state::provisioner::arc_zonal_shift::RESOURCE_IDENTIFIER_PROPERTY)
        }
        // AWS IoT's `CreateProvisioningTemplate` takes a `templateName` — "Ref returns the
        // provisioning template name" — so the type publishes `TemplateName`; the type's last
        // segment is `ProvisioningTemplate`, so neither `ProvisioningTemplateName` nor `Name`
        // finds it. That name is what the template is CREATED under and the identifier every
        // call on one takes, so it is the physical id.
        crate::state::provisioning::iot_provisioning_resources::IOT_PROVISIONING_TEMPLATE => {
            Some("TemplateName")
        }
        // The same service's `CreateRoleAlias` takes the alias's own text as its `roleAlias`
        // member — "Ref returns the role alias" — so the type publishes `RoleAlias`; the
        // type's last segment is `RoleAlias`, so neither `RoleAliasName` nor `Name` finds it.
        crate::state::provisioning::iot_provisioning_resources::IOT_ROLE_ALIAS => {
            Some("RoleAlias")
        }
        // The Amazon SES API v2 spells three of its resources' name members with the
        // resource's own noun rather than with the CloudFormation type's last segment:
        // `CreateDedicatedIpPool` takes a `PoolName`, `CreateMultiRegionEndpoint` an
        // `EndpointName` and `CreateConfigurationSetEventDestination` an
        // `EventDestinationName` — each `@required`, each the handle every later call on the
        // resource takes, and each what its type's `Ref` returns. The types' last segments are
        // `DedicatedIpPool`, `MultiRegionEndpoint` and `ConfigurationSetEventDestination`, so
        // neither the `<Type>Name` convention nor plain `Name` finds any of them, and a
        // generated `<stack>-<logical id>-<unique id>` would name no resource that service
        // holds. (`AWS::SES::ContactList`'s `ContactListName` and `AWS::SES::Tenant`'s
        // `TenantName` ARE the convention, and `AWS::SES::VdmAttributes` names no resource at
        // all — it is the account's own configuration.)
        crate::state::provisioner::ses_v2_resources::SES_DEDICATED_IP_POOL => {
            Some(crate::state::provisioner::ses_v2_resources::POOL_NAME_PROPERTY)
        }
        crate::state::provisioner::ses_v2_resources::SES_MULTI_REGION_ENDPOINT => {
            Some(crate::state::provisioner::ses_v2_resources::ENDPOINT_NAME_PROPERTY)
        }
        crate::state::provisioner::ses_v2_resources::SES_CONFIGURATION_SET_EVENT_DESTINATION => {
            Some(crate::state::provisioner::ses_v2_resources::EVENT_DESTINATION_NAME_PROPERTY)
        }
        // A monitoring subscription is identified by the DISTRIBUTION it is made on: every
        // call on one binds that `DistributionId` as its URI label, CloudFront mints no
        // identifier for the subscription itself, and a distribution has at most one — so the
        // id the resource carries is the distribution's, which is what "Ref returns" for this
        // type and what its create, read and delete each take.
        CLOUDFRONT_MONITORING_SUBSCRIPTION => Some("DistributionId"),
        // API Gateway's `CreateDomainName` takes the `DomainName` the resource IS, on both
        // of its control planes, and that name is what either type's `Ref` returns — the
        // type's last segment is `DomainName`, so neither `DomainNameName` nor `Name` finds
        // it.
        APIGATEWAY_DOMAIN_NAME | APIGATEWAYV2_DOMAIN_NAME => Some("DomainName"),
        // The same service keys a DOCUMENTATION SNAPSHOT by the version itself: "Ref returns
        // the documentation version", `CreateDocumentationVersion$documentationVersion` is the
        // version the snapshot is created under, and every call on one takes that version
        // (`GetDocumentationVersion$documentationVersion`, `Stage$documentationVersion`). The
        // type's last segment is `DocumentationVersion`, so neither `DocumentationVersionName`
        // nor `Name` finds it, and a generated `<stack>-<logical id>-<unique id>` would name
        // no snapshot that service holds.
        APIGATEWAY_DOCUMENTATION_VERSION => Some("DocumentationVersion"),
        // AppSync addresses a custom domain, and the mapping of an API onto it, by the
        // `DomainName` the resource IS: every operation on either binds that name as its
        // `@httpLabel` and the service mints no identifier of its own, so it is the
        // identifier each type publishes — the domain's `Ref` and the mapping's
        // `ApiAssociationIdentifier`. The domain type's last segment is `DomainName` and the
        // mapping's is `DomainNameApiAssociation`, so neither convention finds it.
        crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME
        | crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME_API_ASSOCIATION => {
            Some("DomainName")
        }
        // Amazon ECR registers a pull through cache rule UNDER its prefix: "the repository name
        // prefix to use when caching images from the source registry"
        // (`CreatePullThroughCacheRule$ecrRepositoryPrefix`) is what every call on a rule
        // addresses it by, and "Ref returns the EcrRepositoryPrefix" — so the declared prefix is
        // this resource's physical id. The type's last segment is `PullThroughCacheRule`, so
        // neither `PullThroughCacheRuleName` nor `Name` finds it, and a generated
        // `<stack>-<logical id>-<unique id>` would name a prefix no image reference carries.
        crate::state::provisioning::ecr_pull_through_cache_rule::ECR_PULL_THROUGH_CACHE_RULE => {
            Some("EcrRepositoryPrefix")
        }
        ECR_PUBLIC_REPOSITORY => Some("RepositoryName"),
        // An AWS End User Messaging SMS and Voice RESOURCE POLICY *is* the document attached
        // to another resource: `PutResourcePolicy` takes that resource's `ResourceArn` and
        // mints no identifier of its own, `GetResourcePolicy` and `DeleteResourcePolicy`
        // address the document by the same ARN, and "Ref returns the ResourceArn" — so the
        // declared ARN is this resource's physical id. The type's last segment is
        // `ResourcePolicy`, so neither `ResourcePolicyName` nor `Name` finds it, and a
        // generated `<stack>-<logical id>-<unique id>` would name no resource at all.
        crate::state::provisioner::sms_voice::SMSVOICE_RESOURCE_POLICY => Some("ResourceArn"),
        // An Amazon ECR pull-time-update exclusion IS the IAM principal it excludes:
        // `RegisterPullTimeUpdateExclusion` takes that `principalArn` and no identifier of
        // its own, `DeregisterPullTimeUpdateExclusion` addresses the record by the same ARN,
        // and `ListPullTimeUpdateExclusions` reports nothing else about one — so the declared
        // `PrincipalArn` is this resource's physical id. The type's last segment is
        // `PullTimeUpdateExclusion`, so neither `PullTimeUpdateExclusionName` nor `Name`
        // finds it, and a generated `<stack>-<logical id>-<unique id>` would name no
        // principal that registry can exclude at all.
        ECR_PULL_TIME_UPDATE_EXCLUSION => Some("PrincipalArn"),
        // An AWS Elemental MediaConvert certificate association IS the certificate it trusts:
        // `AssociateCertificate` and `DisassociateCertificate` each take that `Arn` and no
        // identifier of their own, and "Ref returns" it — so the declared `Arn` is this
        // resource's physical id. The type's last segment is `CertificateAssociation`, so
        // neither `CertificateAssociationName` nor `Name` finds it, and the type publishes no
        // name property at all.
        MEDIACONVERT_CERTIFICATE_ASSOCIATION => Some("Arn"),
        // `RegisterInstance$InstanceId` is "an identifier that you want to associate with the
        // instance", which is what identifies a registered instance in Cloud Map and what
        // "Ref returns" for the type — so the declaration's own `InstanceId` is this
        // resource's name. The type's last segment is `Instance`, so neither `InstanceName`
        // nor `Name` finds it, and the type publishes no name property at all.
        crate::state::template::SERVICEDISCOVERY_INSTANCE => {
            Some(crate::state::template::SERVICEDISCOVERY_INSTANCE_ID_PROPERTY)
        }
        // AWS IoT's `CreateTopicRule` takes a `ruleName` — "Ref returns the rule name" — so
        // the type publishes `RuleName`; the type's last segment is `TopicRule`, so neither
        // `TopicRuleName` nor `Name` finds it. That name is what the rule is CREATED under and
        // the identifier every call on one takes, so it is the physical id.
        crate::state::provisioning::iot_topic_rule::IOT_TOPIC_RULE => {
            Some(crate::state::provisioning::iot_topic_rule::RULE_NAME)
        }
        // The same service's `CreateStream` takes a `streamId` — "Ref returns the stream ID"
        // — and `CreateOTAUpdate` an `otaUpdateId`, each bound as that call's `@httpLabel`, so
        // the types publish `StreamId` and `OtaUpdateId`; the types' last segments are `Stream`
        // and `OTAUpdate`, so neither `StreamName`/`OTAUpdateName` nor `Name` finds either.
        // That id is what the resource is CREATED under and the identifier every call on one
        // takes, so it is the physical id.
        crate::state::provisioning::iot_ota_resources::IOT_STREAM => {
            Some(crate::state::provisioning::iot_ota_resources::STREAM_ID)
        }
        crate::state::provisioning::iot_ota_resources::IOT_OTA_UPDATE => {
            Some(crate::state::provisioning::iot_ota_resources::OTA_UPDATE_ID)
        }
        // Amazon SES's `CreateReceiptRuleSet` takes a `RuleSetName` — "Ref returns the rule
        // set name" — so the type publishes `RuleSetName`; the type's last segment is
        // `ReceiptRuleSet`, so neither `ReceiptRuleSetName` nor `Name` finds it.
        SES_RECEIPT_RULE_SET => Some("RuleSetName"),
        // The same service's `CreateEmailIdentity` takes the identity's own text as its
        // `EmailIdentity` member — "Ref returns the email identity" — so the type publishes
        // `EmailIdentity`; the type's last segment is `EmailIdentity`, so neither
        // `EmailIdentityName` nor `Name` finds it. That text is what the identity is CREATED
        // under and the identifier every SES operation on one takes, so it is the physical
        // id: a generated `<stack>-<logical id>-<unique id>` would name no identity the
        // owning service holds.
        SES_EMAIL_IDENTITY => Some("EmailIdentity"),
        // Neptune Analytics' `CreateGraphSnapshot` takes a `snapshotName`, so the type
        // publishes `SnapshotName`; the type's last segment is `GraphSnapshot`, so neither
        // `GraphSnapshotName` nor `Name` finds it. (The GRAPH's own `GraphName` IS the
        // convention, its last segment being `Graph`.)
        NEPTUNE_GRAPH_GRAPH_SNAPSHOT => Some("SnapshotName"),
        // Amazon Redshift's `CreateCluster` takes a `ClusterIdentifier` — "You use this
        // identifier to refer to the cluster for any subsequent cluster operations" — so
        // the type publishes `ClusterIdentifier`; the type's last segment is `Cluster`, so
        // neither `ClusterName` nor `Name` finds it.
        REDSHIFT_CLUSTER => Some("ClusterIdentifier"),
        // The same service's `CreateClusterParameterGroup` takes a `ParameterGroupName`, and
        // the type publishes it — "Ref returns the parameter group name" — so the name the
        // template states is the group's. The type's last segment is `ClusterParameterGroup`,
        // so neither `ClusterParameterGroupName` nor `Name` finds it.
        crate::state::provisioner::redshift_parameter_groups::REDSHIFT_CLUSTER_PARAMETER_GROUP => {
            Some("ParameterGroupName")
        }
        // The same service's `CreateEventSubscription` takes a `SubscriptionName` — "the name of
        // the event subscription to be created" — and the type publishes it, so the name the
        // template states is the subscription's. The type's last segment is `EventSubscription`,
        // so neither `EventSubscriptionName` nor `Name` finds it.
        crate::state::provisioner::redshift_event_subscriptions::REDSHIFT_EVENT_SUBSCRIPTION => {
            Some("SubscriptionName")
        }
        // The same service's `CreateSnapshotSchedule` takes a `ScheduleIdentifier` — "a unique
        // identifier for a snapshot schedule" — and the type publishes it, so the identifier the
        // template states is the schedule's. The type's last segment is `SnapshotSchedule`, so
        // neither `SnapshotScheduleName` nor `Name` finds it.
        crate::state::provisioner::redshift_snapshot_schedules::REDSHIFT_SNAPSHOT_SCHEDULE => {
            Some(crate::state::provisioner::redshift_snapshot_schedules::SCHEDULE_IDENTIFIER_PROPERTY)
        }
        // The same service's `CreateClusterSnapshot` takes a `SnapshotIdentifier` — "the snapshot
        // identifier that is provided in the request", which every call on a manual snapshot
        // addresses it by — and the type publishes it. The type's last segment is `Snapshot`, so
        // neither `SnapshotName` nor `Name` finds it.
        crate::state::provisioner::redshift_cluster_snapshots::REDSHIFT_SNAPSHOT => {
            Some(crate::state::provisioner::redshift_cluster_snapshots::SNAPSHOT_IDENTIFIER_PROPERTY)
        }
        // Amazon ElastiCache's `CreateCacheCluster` takes a `CacheClusterId`, and the type
        // publishes it as `ClusterName` — "Ref returns the name of the cache cluster" — so
        // neither `CacheClusterName` nor `Name` finds it. That name is what the cluster is
        // CREATED under and the identifier every ElastiCache call on one takes, so it is the
        // physical id.
        crate::state::provisioner::elasticache_caches::ELASTICACHE_CACHE_CLUSTER => {
            Some("ClusterName")
        }
        // The same service's `CreateReplicationGroup` takes a `ReplicationGroupId`, and the
        // type publishes it under that name — "Ref returns the replication group's id" — while
        // the type's last segment is `ReplicationGroup`, so neither `ReplicationGroupName` nor
        // `Name` finds it. That id is what the group is CREATED under and the identifier every
        // ElastiCache call on one takes, so it is the physical id.
        crate::state::provisioner::elasticache_replication_groups::ELASTICACHE_REPLICATION_GROUP => {
            Some(
                crate::state::provisioner::elasticache_replication_groups::REPLICATION_GROUP_ID_PROPERTY,
            )
        }
        // The same service's `CreateCacheSubnetGroup` takes a `CacheSubnetGroupName`, and the
        // type publishes it under that name — "Ref returns the name of the cache subnet group"
        // — while the type's last segment is `SubnetGroup`, so neither `SubnetGroupName` nor
        // `Name` finds it. That name is what the group is CREATED under and the name a cache's
        // own `CacheSubnetGroupName` resolves against, so it is the physical id.
        crate::state::provisioner::elasticache_subnet_groups::ELASTICACHE_SUBNET_GROUP => {
            Some("CacheSubnetGroupName")
        }
        // Amazon Cognito's `CreateGroup` takes `GroupName`, so the type publishes
        // `GroupName` — the type's last segment is `UserPoolGroup`, so neither
        // `UserPoolGroupName` nor `Name` finds it.
        COGNITO_USER_POOL_GROUP => Some("GroupName"),
        // The same service's `CreateIdentityProvider` takes a `ProviderName`, so the type
        // publishes `ProviderName` — the type's last segment is `UserPoolIdentityProvider`,
        // so neither `UserPoolIdentityProviderName` nor `Name` finds it. That name is what
        // the provider is CREATED under and the identifier every cognito-idp call on one
        // takes beside its pool, so it is the physical id.
        COGNITO_USER_POOL_IDENTITY_PROVIDER => Some("ProviderName"),
        // The same service's `CreateUserPoolDomain` takes a `Domain` — the domain string
        // `DescribeUserPoolDomain` resolves a pool's domain by, and what "Ref returns" for
        // the type — so the type publishes `Domain`; the type's last segment is
        // `UserPoolDomain`, so neither `UserPoolDomainName` nor `Name` finds it. That string
        // is what the domain is CREATED under and the identifier every call on one takes
        // beside its pool, so it is the physical id.
        COGNITO_USER_POOL_DOMAIN => Some("Domain"),
        // The same service's `CreateResourceServer` takes an `Identifier` — "a unique
        // resource server identifier" — beside the resource server's `Name`, and that
        // identifier is what every call on one takes and what a custom scope of it is spelled
        // with, so it is the physical id rather than the `Name` the convention would find.
        COGNITO_USER_POOL_RESOURCE_SERVER => Some("Identifier"),
        // The same service's `AdminCreateUser` takes a `Username` — "the value that you want
        // to set as the username sign-in attribute", which every call on a user takes beside
        // its pool and what "Ref returns" for the type — so the type publishes `Username`; the
        // type's last segment is `UserPoolUser`, so neither `UserPoolUserName` nor `Name`
        // finds it.
        COGNITO_USER_POOL_USER => Some("Username"),
        // Amazon EC2's `CreateSecurityGroup` takes a `GroupName`, so the type publishes
        // `GroupName` — the type's last segment is `SecurityGroup`, so neither
        // `SecurityGroupName` nor `Name` finds it. That name is what the group is CREATED
        // under ([`super::provisioner`]), while the id the create answers with is the
        // identifier the type's `Ref` returns.
        EC2_SECURITY_GROUP => Some("GroupName"),
        // Amazon MSK's `CreateClusterV2` takes a `ClusterName` for a serverless cluster
        // just as `CreateCluster` does for a provisioned one, so the serverless type
        // publishes `ClusterName` — the type's last segment is `ServerlessCluster`, so
        // neither `ServerlessClusterName` nor `Name` finds it. (The provisioned type's own
        // `ClusterName` IS the convention, its last segment being `Cluster`.)
        MSK_SERVERLESS_CLUSTER => Some("ClusterName"),
        // Amazon CloudWatch Logs's `PutMetricFilter` takes a `filterName` — "Ref returns the
        // metric filter name" — so the type publishes `FilterName`; the type's last segment
        // is `MetricFilter`, so neither `MetricFilterName` nor `Name` finds it. Its
        // `PutSubscriptionFilter` takes the same `filterName` — "Ref returns the
        // subscription filter name" — for the same reason.
        crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER
        | crate::state::provisioning::logs_resources::LOGS_SUBSCRIPTION_FILTER => {
            Some("FilterName")
        }
        // Amazon CloudWatch's `PutCompositeAlarm` takes the `AlarmName` every call about an
        // alarm takes — "Ref returns the alarm name" — so the type publishes `AlarmName`; the
        // type's last segment is `CompositeAlarm`, so neither `CompositeAlarmName` nor `Name`
        // finds it. (The METRIC alarm type's own `AlarmName` IS the convention, its last
        // segment being `Alarm`.)
        crate::state::provisioner::cloudwatch_composite_alarms::CLOUDWATCH_COMPOSITE_ALARM => {
            Some(crate::state::provisioner::cloudwatch_composite_alarms::COMPOSITE_ALARM_NAME_MEMBER)
        }
        // Amazon DynamoDB's `CreateTable` takes the `TableName` of the table a global table
        // IS in each of its Regions — "Ref returns the table name" for
        // `AWS::DynamoDB::GlobalTable` as it does for `AWS::DynamoDB::Table` — so the type
        // publishes `TableName`; the type's last segment is `GlobalTable`, so neither
        // `GlobalTableName` nor `Name` finds it. That name is what every regional table of
        // the group is CREATED under and the identifier every call on one takes, so it is
        // the physical id.
        crate::state::template::DYNAMODB_GLOBAL_TABLE => Some("TableName"),
        // Amazon Rekognition's `CreateCollection` takes a `CollectionId` — the case-sensitive
        // id every call on a face collection takes, and what "Ref returns" for the type — so
        // the type publishes `CollectionId`; the type's last segment is `Collection`, so
        // neither `CollectionName` nor `Name` finds it. That id is what the collection is
        // CREATED under, so it is the physical id: a generated `<stack>-<logical id>-<unique
        // id>` would name no collection the owning service holds.
        crate::state::provisioner::rekognition_resources::REKOGNITION_COLLECTION => {
            Some(crate::state::provisioner::rekognition_resources::COLLECTION_ID_PROPERTY)
        }
        // Amazon Transcribe's `CreateMedicalVocabulary` takes the vocabulary's own name as its
        // `VocabularyName` member — the name every call of that service on a medical custom
        // vocabulary addresses it by — so `AWS::Transcribe::MedicalVocabulary` publishes
        // `VocabularyName`, where the type's last segment is `MedicalVocabulary`: neither
        // `MedicalVocabularyName` nor `Name` finds it, and a generated `<stack>-<logical
        // id>-<unique id>` would name no vocabulary that service holds. (The CUSTOM
        // vocabulary's own `VocabularyName` IS the convention, its last segment being
        // `Vocabulary`, as is a filter's `VocabularyFilterName`.)
        crate::state::provisioner::transcribe_resources::TRANSCRIBE_MEDICAL_VOCABULARY => {
            Some("VocabularyName")
        }
        // Its `CreateCallAnalyticsCategory` takes the category's own name as its `CategoryName`
        // member for the same reason, where that type's last segment is
        // `CallAnalyticsCategory`: neither `CallAnalyticsCategoryName` nor `Name` finds it.
        crate::state::provisioner::transcribe_resources::TRANSCRIBE_CALL_ANALYTICS_CATEGORY => {
            Some("CategoryName")
        }
        // An `AWS::Glue::UserDefinedFunction` states the function's name inside the
        // `FunctionInput` its owning API takes the definition in
        // ([`declared_name_paths`]); a declaration that publishes it as a property of its own
        // spells it `FunctionName`, where the type's last segment is `UserDefinedFunction`:
        // neither `UserDefinedFunctionName` nor `Name` finds it, and a generated
        // `<stack>-<logical id>-<unique id>` would name no function the declaration asked for.
        crate::state::provisioner::glue_user_defined_functions::GLUE_USER_DEFINED_FUNCTION => {
            Some(crate::state::provisioner::glue_user_defined_functions::GLUE_FUNCTION_NAME_MEMBER)
        }
        // AWS Glue's `RegisterConnectionType` takes the registered type's own name as its
        // `ConnectionType` member — the one value `DescribeConnectionType` and
        // `DeleteConnectionType` each address a registration by — so `AWS::Glue::ConnectionType`
        // publishes `ConnectionType`, where the type's last segment is `ConnectionType`: the
        // convention would look for `ConnectionTypeName`, which finds nothing, and a generated
        // `<stack>-<logical id>-<unique id>` would name no registration the declaration asked
        // for.
        crate::state::provisioner::glue_connections::GLUE_CONNECTION_TYPE => {
            Some(crate::state::provisioner::glue_connections::GLUE_CONNECTION_TYPE_PROPERTY)
        }
        // An `AWS::Glue::IntegrationResourceProperty` declares no name at all: the record is the
        // processing properties OF one integration resource, which every call about them
        // addresses by that resource's `ResourceArn` alone, so the ARN the declaration states is
        // what identifies the resource and what its `Ref` returns
        // ([`crate::state::provisioner::glue_integration_properties`]).
        crate::state::provisioner::glue_integration_properties::GLUE_INTEGRATION_RESOURCE_PROPERTY => {
            Some(crate::state::provisioner::glue_integration_properties::GLUE_RESOURCE_ARN_PROPERTY)
        }
        _ => None,
    }
}

/// The nested member paths a resource type can state its NAME at, for a type whose owning API
/// takes that name inside an INPUT STRUCTURE rather than as a member of the create's own
/// request — so neither convention [`physical_name`] reads, nor the per-type property
/// [`declared_name_property`] names, can reach it. The EMPTY list for a type that states its
/// name nowhere nested.
///
/// AWS Glue's `CreateDatabase` takes the database's name as `DatabaseInput$Name` and its
/// `CreateTable` the table's as `TableInput$Name`, and `AWS::Glue::Database` and
/// `AWS::Glue::Table` publish exactly those structures as their properties. The name inside
/// is still the name the resource is CREATED under and the identifier every operation on it
/// takes, so it is the physical id — read here, before the conventions, because a type
/// naming itself this way carries no name property at all.
///
/// SEVERAL paths, because a type can publish the input structure under one of several
/// properties: an `AWS::Glue::Classifier` declares exactly ONE of four classifier definitions
/// and the name lives inside whichever it declares, so the first path the declaration carries
/// is the one that names the resource.
pub(super) fn declared_name_paths(resource_type: &str) -> &'static [&'static [&'static str]] {
    match resource_type {
        GLUE_DATABASE => &[&["DatabaseInput", "Name"]],
        GLUE_TABLE => &[&["TableInput", "Name"]],
        // The four AWS Glue resources whose owning API takes the name inside the input
        // structure its own create carries: a classifier's inside the ONE of four definitions
        // the declaration states, a connection's inside its `ConnectionInput`, and a
        // user-defined function's inside its `FunctionInput` — spelled `FunctionName` there
        // rather than `Name`, a function's name being its full noun on both sides.
        crate::state::provisioner::glue_classifiers::GLUE_CLASSIFIER => {
            crate::state::provisioner::glue_classifiers::GLUE_CLASSIFIER_NAME_PATHS
        }
        crate::state::provisioner::glue_connections::GLUE_CONNECTION => {
            crate::state::provisioner::glue_connections::GLUE_CONNECTION_NAME_PATHS
        }
        crate::state::provisioner::glue_user_defined_functions::GLUE_USER_DEFINED_FUNCTION => {
            crate::state::provisioner::glue_user_defined_functions::GLUE_FUNCTION_NAME_PATHS
        }
        // `AWS::Budgets::Budget` states the budget's name as the `BudgetName` INSIDE its one
        // `Budget` property — the type's own syntax publishes that property, the notifications
        // created with it and its tags, and nothing else — while AWS Budgets takes that name
        // inside the `Budget` its `CreateBudget` carries. The name is what the budget is
        // created under, the one handle `DescribeBudget`, `UpdateBudget` and `DeleteBudget`
        // each address a budget by, and what the type's `Ref` returns ("Ref returns the budget
        // name"), so it is the physical id: a generated `<stack>-<logical id>-<unique id>`
        // would name no budget the declaration asked for.
        crate::state::provisioner::budgets::BUDGETS_BUDGET => {
            &[&["Budget", "BudgetName"]]
        }
        // `AWS::SES::ConfigurationSetEventDestination` states the destination's name as the
        // `Name` INSIDE its `EventDestination` property — the type's own syntax publishes that
        // property and `ConfigurationSetName`, and nothing else — while the owning API takes
        // the name beside the destination definition, as
        // `CreateConfigurationSetEventDestination$EventDestinationName`. That name is what the
        // destination is created under, what
        // `GetConfigurationSetEventDestinations` reports it as and what the type's `Ref`
        // returns ("Ref returns the event destination id"), so it is the physical id: a
        // generated `<stack>-<logical id>-<unique id>` would name no destination the
        // declaration asked for. A declaration stating the name through the
        // `EventDestinationName` property the registry schema publishes beside it is read by
        // [`declared_name_property`] instead; either names the same destination.
        crate::state::provisioner::ses_v2_resources::SES_CONFIGURATION_SET_EVENT_DESTINATION => {
            &[&["EventDestination", "Name"]]
        }
        _ => &[],
    }
}

/// The value a declaration's properties carry at a nested member path, or `None` where the
/// declaration carries no member at it ([`declared_name_path`]).
pub(crate) fn property_at<'a>(properties: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter()
        .try_fold(properties, |document, member| document.get(member))
}

/// The LABEL an AgentCore identifier derived from `name` carries: `name` reduced to the
/// characters that identifier's documented pattern admits, cut to
/// [`AGENTCORE_LABEL_CHARS`], and made to start with a letter.
///
/// The three AgentCore identifier patterns admit three different label alphabets
/// (`[a-zA-Z0-9-_]` for a memory, `[a-zA-Z0-9_]` for a runtime, lower-case
/// `[0-9a-z]` with single `-` separators for a gateway), so `admits` is the pattern's
/// alphabet and `lowercase` says whether the pattern admits upper case at all. A
/// CloudFormation physical name (`<stack>-<logical id>-<unique id>`) is not inside any of
/// them, which is why it is reduced here rather than used as it is: an identifier this
/// emulator reports must be of the form the owning service's model publishes.
///
/// `fallback` is the single letter the label starts with when `name` begins with
/// something the pattern cannot (a digit, or a character that was dropped) — every one of
/// the patterns requires a leading letter except the gateway's, and a leading letter
/// satisfies that one too.
pub(super) fn agentcore_label(name: &str, admits: fn(char) -> bool, lowercase: bool, fallback: char) -> String {
    let source = if lowercase {
        name.to_ascii_lowercase()
    } else {
        name.to_string()
    };
    let kept: String = source.chars().filter(|c| admits(*c)).collect();
    // A `-` may not repeat in a gateway label (`([0-9a-z][-]?){1,48}` allows at most one
    // after each character) and may not end it, since the suffix adds its own.
    let mut label = String::with_capacity(kept.len() + 1);
    if !kept.starts_with(|c: char| c.is_ascii_alphabetic()) {
        label.push(fallback);
    }
    for c in kept.chars() {
        if c == '-' && (label.is_empty() || label.ends_with('-')) {
            continue;
        }
        label.push(c);
    }
    label.truncate(AGENTCORE_LABEL_CHARS);
    while label.ends_with('-') {
        label.pop();
    }
    if label.is_empty() {
        label.push(fallback);
    }
    label
}

/// Whether `c` is admitted by a memory identifier's label alphabet
/// (`MemoryId`: `[a-zA-Z][a-zA-Z0-9-_]{0,99}`).
pub(super) fn memory_label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Whether `c` is admitted by an agent-runtime identifier's label alphabet
/// (`AgentRuntimeId`: `[a-zA-Z][a-zA-Z0-9_]{0,99}`, which has no `-`).
pub(super) fn runtime_label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `c` is admitted by a gateway identifier's label alphabet
/// (`GatewayId`: `([0-9a-z][-]?){1,100}`, which is lower case only).
pub(super) fn gateway_label_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
}
