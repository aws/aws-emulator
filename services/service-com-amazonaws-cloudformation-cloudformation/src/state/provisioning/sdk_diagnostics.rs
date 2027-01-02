// SPDX-License-Identifier: CC0-1.0

use super::*;

/// The one denial CloudFormation does NOT report as an ordinary authorization failure: the
/// one a handler's TAGGING call earned, which its plugin wraps in its own guidance and files
/// under its own class ([`tagging_denial`]).
mod tagging_denial;

/// The SDK service NAME the diagnostic below names a called service by, per SIGNING name.
///
/// A resource provider calls the service that owns the type through an AWS SDK, and what it
/// reports when that call is refused is the SDK's exception message: the service's own
/// message followed by the SDK's own diagnostic of the call ([`sdk_diagnostic`]). The
/// service in that diagnostic is the SDK's name for it, which is NOT the signing name the
/// request was signed with — Amazon OpenSearch Service signs `es` and its SDK names it
/// `OpenSearch`, that model's own `sdkId`.
///
/// One entry per service whose reported wording this emulator pins; a service with no entry
/// has its message reported exactly as it worded it, with no diagnostic invented for it.
/// Each entry also carries the SHAPE that service's SDK words the diagnostic in
/// ([`SdkDiagnostic`]), which is the SDK's and cannot be derived from the service.
pub(super) const SDK_SERVICE_NAMES: &[(&str, &str, SdkDiagnostic)] = &[
    // IAM Access Analyzer's SDK names it `AccessAnalyzer` — that model's own `sdkId`
    // (`AccessAnalyzer`, `smithy_query(query="service_info")` on that service's model), which
    // is also the middle segment of the type names of its resources, so the name is neither
    // its signing name (`access-analyzer`) nor that name initial-capped. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::AccessAnalyzer::Analyzer` whose declared `Type` is outside the set that service
    // publishes carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `accessanalyzer__cloudformation.deploy-accessanalyzer-analyzer-invalid-type-rejected-\
    // and-rolled-back`, whose reason reads `<the service's sentence> (Service: AccessAnalyzer,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)`). The two resource types this
    // emulator provisions over this signing name are both that service's
    // ([`provisioner::access_analyzer`]).
    (
        crate::state::provisioner::access_analyzer::ACCESS_ANALYZER_SIGNING_NAME,
        "AccessAnalyzer",
        SdkDiagnostic::Attempts,
    ),
    // Certificate Manager's SDK names it by that model's own `sdkId` (`ACM`,
    // `smithy_query(query="service_info")` on that service's model), which is neither its
    // signing name (`acm`) nor the `cloudFormationName` the type names of its resources carry
    // (`CertificateManager`). The shape is the one naming the refused OPERATION and that
    // service's error code, as the recorded `ResourceStatusReason` of the
    // `AWS::CertificateManager::AcmeEndpoint` whose replacement that service refused carries it
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-\
    // rejected`, whose reason names the create it was refused on, the status `400` and the code
    // `ValidationException` under `HandlerErrorCode: InvalidRequest`). The diagnostic is worded
    // only for a call whose arm STATES the operation it made ([`sdk_diagnostic`]), which is the
    // arm that has recorded evidence of this wording.
    (
        crate::state::provisioner::ACM_SIGNING_NAME,
        "ACM",
        SdkDiagnostic::Operation,
    ),
    // Amazon Web Services Private CA's SDK names it `AWSACMPCA` — the name that service's own
    // SDK client carries, which is neither its signing name (`acm-pca`) nor its `sdkId` (`ACM
    // PCA`, `smithy_query(query="service_info")` on that service's model). The shape is the
    // PROXIED one, naming the error code and closing with the proxy the call was made through,
    // as the recorded `ResourceStatusReason` of an `AWS::ACMPCA::Permission` whose declared
    // principal that service does not grant to carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `acm-pca__cloudformation.deploy-cfn-acmpca-permission-invalid-principal-rejected`, whose
    // reason quotes `<the service's sentence> (Service: AWSACMPCA; Status Code: 400; Error
    // Code: ValidationException; Request ID: …; Proxy: null)`). The four resource types this
    // emulator provisions over this signing name are all that service's
    // ([`crate::state::provisioner::create_ca_permission`] and the arms beside it).
    ("acm-pca", "AWSACMPCA", SdkDiagnostic::Proxied),
    // Amplify UI Builder's SDK names it `AmplifyUiBuilder` — that model's own `sdkId`
    // (`AmplifyUIBuilder`, `smithy_query(query="service_info")` on that service's model)
    // written with only the initial of each word capitalised, which is the client name its
    // SDK carries, exactly as Clean Rooms ML's below is. The shape is the ATTEMPT-counting
    // one, as the recorded `ResourceStatusReason` of an `AWS::AmplifyUIBuilder::Form` whose
    // declared `Name` that service does not accept for an entity carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `amplify__amplifyuibuilder__cloudformation.deploy-amplifyuibuilder-form-invalid-name-rejected-and-rolled-back`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: AmplifyUiBuilder, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InternalFailure)`). The three resource types this
    // emulator provisions over this signing name are all that service's
    // ([`provisioner::amplify_ui_builder`]).
    (
        "amplifyuibuilder",
        "AmplifyUiBuilder",
        SdkDiagnostic::Attempts,
    ),
    // Amazon API Gateway's SDK names it `ApiGateway` — that model's own
    // `awsService.cloudFormationName`, which is also the name its SDK client carries
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "API Gateway"`,
    // `cloudFormationName: ApiGateway`). The shape is the bare ENVELOPE, with no attempt
    // count after it, as the recorded `ResourceStatusReason` of an
    // `AWS::ApiGateway::Deployment` created for a REST API that has no methods carries it
    // (`"<the service's sentence> (Service: ApiGateway, Status Code: 400, Request ID: …)"`,
    // where Amazon Route 53's below carries `(SDK Attempt Count: …)` past the closing
    // parenthesis). This signing name is SHARED with API Gateway v2, whose own surface is
    // bound under a URI prefix of its own and is therefore named by its own SDK rather than
    // by this entry ([`SDK_SHARED_NAME_PREFIXES`]); this one answers for the REST control
    // plane's types ([`provisioning::apigateway_rest_api`]). The providers of the api ITSELF
    // and of a METHOD on it word the ATTEMPT-counting shape, which is recorded per provider
    // ([`SDK_PROVIDER_SHAPES`]).
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "ApiGateway",
        SdkDiagnostic::Envelope,
    ),
    // API Portal's SDK names it `ApiPortal` — that model's own `sdkId` (`APIPortal`,
    // `smithy_query(query="service_info")` on that service's model) written with only the initial
    // of each word capitalised, which is the client name its SDK carries, exactly as Amplify UI
    // Builder's above is. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::APIPortal::ProductPage` declared under a product that
    // service holds none of carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `apiportal__cloudformation.deploy-product-page-for-unknown-product-rejected`, whose
    // reason reads `<the service's sentence> (Service: ApiPortal, Status Code: 404, Request ID: …)
    // (SDK Attempt Count: …)` under `HandlerErrorCode: NotFound`, and the same with
    // `Status Code: 400` for a portal including a product ARN it resolves to nothing). The four
    // resource types this emulator provisions over this signing name are all that service's
    // ([`crate::state::provisioner::apiportal_resources`]).
    (
        crate::state::provisioner::apiportal_resources::APIPORTAL_SIGNING_NAME,
        "ApiPortal",
        SdkDiagnostic::Attempts,
    ),
    // AWS AppConfig's SDK names it by that model's own `sdkId`, which is also the
    // `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "AppConfig"`,
    // `cloudFormationName: AppConfig`). The shape is the bare ENVELOPE, with no attempt count
    // after it, as the recorded `ResourceStatusReason` of an `AWS::AppConfig::Application`
    // whose declared name is longer than that service's maximum carries it (`"<the service's
    // sentence> (Service: AppConfig, Status Code: 400, Request ID: …)"`, where Amazon Route 53's
    // below carries `(SDK Attempt Count: …)` past the closing parenthesis). The four resource
    // types this emulator provisions over this signing name are all that service's
    // ([`provisioning::appconfig_resources`]).
    ("appconfig", "AppConfig", SdkDiagnostic::Envelope),
    // Amazon AppFlow's SDK names it `Appflow` — that model's own `sdkId`, which is also the
    // `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "Appflow"`,
    // `cloudFormationName: Appflow`), so the name is not the signing name (`appflow`) nor that
    // name initial-capped. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::AppFlow::ConnectorProfile` whose declared Data API role
    // that service's connector could not take on carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `appflow__cloudformation.deploy-appflow-connector-\
    // profile-redshift-bad-data-api-role-update-rejected-and-rolled-back`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: Appflow, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // GeneralServiceException)`). The one resource type this emulator provisions over this
    // signing name is that service's ([`provisioner::appflow_connector_profiles`]).
    ("appflow", "Appflow", SdkDiagnostic::Attempts),
    // Amazon AppIntegrations' SDK names it `AppIntegrations` — that model's own `sdkId`, which
    // is also the `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "AppIntegrations"`,
    // `cloudFormationName: AppIntegrations`), so the name is neither the signing name
    // (`app-integrations`) nor that name initial-capped. The shape is the ATTEMPT-counting one,
    // as the recorded `ResourceStatusReason` of an `AWS::AppIntegrations::DataIntegration`
    // whose declared `SourceURI` names something beneath the bucket carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check `appintegrations__cloudformation__\
    // kms__s3.deploy-appintegrations-data-integration-source-uri-bucket-prefix-rejected`, whose
    // reason reads `<the service's sentence> (Service: AppIntegrations, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)`). The one resource type this emulator provisions
    // over this signing name is that service's
    // ([`provisioner::appintegrations_data_integrations`]).
    ("app-integrations", "AppIntegrations", SdkDiagnostic::Attempts),
    // Application Auto Scaling's SDK names it by its `sdkId` without the spaces, which is
    // also the `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")`).
    (
        "application-autoscaling",
        "ApplicationAutoScaling",
        SdkDiagnostic::Attempts,
    ),
    // CloudWatch Application Signals' SDK names it by that model's own `sdkId` VERBATIM, the
    // space included (`Application Signals`, `smithy_query(query="service_info")` on that
    // service's model), and words its diagnostic with the refused OPERATION and that service's
    // error code in it, as the recorded `ResourceStatusReason` of a failed
    // `AWS::ApplicationSignals::InstrumentationConfig` carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `application-signals__cloudformation.deploy-\
    // application-signals-instrumentation-config-missing-code-unit-rejected`, whose reason
    // reads `<the service's sentence> (Service: Application Signals; Operation:
    // CreateInstrumentationConfiguration; Status Code: 400; …)`). The three resource types this
    // emulator provisions over this signing name are all that service's
    // ([`provisioner::application_signals`]).
    (
        "application-signals",
        "Application Signals",
        SdkDiagnostic::Operation,
    ),
    // Amazon CloudWatch Application Insights' SDK names it `ApplicationInsights` — that
    // model's own `awsService.cloudFormationName`, which is its `sdkId` (`Application
    // Insights`, `smithy_query(query="service_info")` on that service's model) with the space
    // closed up, as the name its SDK client carries. The shape is the ATTEMPT-counting one, as
    // the recorded `ResourceStatusReason` of an `AWS::ApplicationInsights::Application` over a
    // resource group the account does not hold carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `application-insights__cloudformation__resource-\
    // groups.deploy-applicationinsights-application-missing-resource-group-rejected`, whose
    // reason reads `<the service's sentence> (Service: ApplicationInsights, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)`). The one resource type this emulator provisions
    // over this signing name is that service's ([`provisioner::application_insights`]).
    (
        "applicationinsights",
        "ApplicationInsights",
        SdkDiagnostic::Attempts,
    ),
    // Amazon AppStream 2.0's SDK names it by that model's own `sdkId` (`AppStream`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry — so the name is neither its
    // signing name (`appstream`) nor its endpoint prefix (`appstream2`). The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::AppStream::Application` whose declared `AppBlockArn` names no app block carries it
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `appstream__cloudformation.deploy-appstream-application-missing-app-block-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: AppStream, Status Code: <the status that service answered>, Request ID: …)
    // (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: NotFound)`). Every type this
    // emulator provisions over this signing name is that service's (the streaming estate and
    // the application-and-identity estate beside it,
    // [`crate::state::provisioner::appstream_resources`] and
    // [`crate::state::provisioner::appstream_estate`]).
    ("appstream", "AppStream", SdkDiagnostic::Attempts),
    // AWS AppSync's SDK names it by that model's own `sdkId` (`AppSync`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::AppSync::ChannelNamespace` whose declared `CodeHandlers` that service will not
    // compile carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `appsync__cloudformation.deploy-channel-namespace-cfn-invalid-code-handler-rolls-back`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: AppSync, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`). Every type this emulator
    // provisions over this signing name is that service's (a GraphQL API's own estate,
    // the two custom-domain types, and the Event API types beside them).
    ("appsync", "AppSync", SdkDiagnostic::Attempts),
    // ARC Region Switch's SDK names it `ArcRegionSwitch` — that model's own `sdkId` (`ARC Region
    // switch`, `smithy_query(query="service_info")` on that service's model) written with only
    // the initial of each word capitalised, which is the client name its SDK carries, exactly as
    // Amplify UI Builder's above is; it is also that model's `awsService.cloudFormationName`
    // (`ARCRegionSwitch`) read that way, so it is neither the signing name
    // (`arc-region-switch`) nor that name initial-capped. The shape is the ATTEMPT-counting one,
    // as the recorded `ResourceStatusReason` of an `AWS::ARCRegionSwitch::Plan` whose declared
    // `Regions` name one Region twice carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `arc-region-switch__cloudformation.deploy-arcregionswitch-plan-duplicate-regions-\
    // rejected`, whose reason reads `<the service's sentence> (Service: ArcRegionSwitch, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)`). The one resource type this emulator
    // provisions over this signing name is that service's
    // ([`crate::state::provisioner::arc_region_switch_plans`]).
    (
        crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_SIGNING_NAME,
        "ArcRegionSwitch",
        SdkDiagnostic::Attempts,
    ),
    // Amazon Athena's SDK names it by that model's own `sdkId` (`Athena`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::Athena::CapacityReservation` whose replacement cannot claim the workgroup its
    // still-live predecessor holds carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `athena.deploy-capacity-reservation-rename-with-assigned-workgroup-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Athena, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). Every type this emulator provisions over this
    // signing name is that service's ([`athena_resources`]).
    ("athena", "Athena", SdkDiagnostic::Attempts),
    // Amazon EC2 Auto Scaling's SDK names it `AutoScaling` — that model's own
    // `awsService.cloudFormationName`, which is its `sdkId` (`Auto Scaling`,
    // `smithy_query(query="service_info")` on that service's model) with the space closed up,
    // exactly as Application Auto Scaling's above is. The shape is the ATTEMPT-counting one, as
    // the recorded `ResourceStatusReason` of an `AWS::AutoScaling::AutoScalingGroup` whose
    // declared `DeletionProtection` that service does not accept, and of one whose deletion
    // protection blocks the delete, each carry it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, checks
    // `autoscaling__cloudformation.deploy-cfn-asg-invalid-deletion-protection-value-rejected`
    // and
    // `autoscaling__cloudformation.deploy-cfn-asg-deletion-protection-blocks-delete-until-cleared`,
    // whose reasons read `Resource handler returned message: "<the service's sentence>
    // (Service: AutoScaling, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: …)`). Every type this emulator provisions over this
    // signing name is that service's (the group and its scaling policy,
    // [`provisioner::compute_fleet`] and [`provisioner::auto_scaling_policies`]).
    ("autoscaling", "AutoScaling", SdkDiagnostic::Attempts),
    // AWS Auto Scaling's SDK names it `AutoScalingPlans` — that model's own
    // `awsService.cloudFormationName`, which is its `sdkId` (`Auto Scaling Plans`,
    // `smithy_query(query="service_info")` on that service's model) with the spaces closed up,
    // exactly as Amazon EC2 Auto Scaling's above is, so the name is neither its signing name
    // (`autoscaling-plans`) nor that name initial-capped. The shape is the ATTEMPT-counting one,
    // as the recorded `ResourceStatusReason` of an `AWS::AutoScalingPlans::ScalingPlan` whose
    // instruction states a maximum capacity below its minimum carries it (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check
    // `autoscaling-plans__cloudformation.deploy-scaling-plan-max-below-min-capacity-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // AutoScalingPlans, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken:
    // …, HandlerErrorCode: InvalidRequest)`). The one resource type this emulator provisions
    // over this signing name is that service's ([`provisioner::autoscaling_plans`]).
    (
        crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SIGNING_NAME,
        "AutoScalingPlans",
        SdkDiagnostic::Attempts,
    ),
    // AWS Backup's SDK names it `Backup` — that model's own `sdkId`, which is also the
    // `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "Backup"`,
    // `cloudFormationName: Backup`). The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::Backup::BackupPlan` whose rule declares a
    // `ScheduleExpression` that service does not parse carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `backup__cloudformation.deploy-backup-plan-invalid-schedule-expression-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Backup, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The three resource types this emulator provisions
    // over this signing name are all that service's (the vault, the plan and the selection,
    // [`crate::state::provisioner::create_backup_vault`] and the arms beside it).
    ("backup", "Backup", SdkDiagnostic::Attempts),
    // AWS Batch's SDK names it `Batch` — that model's own `sdkId`, which is also the
    // `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "Batch"`,
    // `cloudFormationName: Batch`) and its signing name initial-capped. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::Batch::ConsumableResource` whose declared `TotalQuantity` is negative carries it
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `batch__cloudformation.deploy-consumable-resource-rejects-negative-quantity`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Batch, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). Every resource type this emulator provisions over
    // this signing name is that service's — the consumable resource
    // ([`crate::state::provisioner::create_batch_consumable_resource`]), the job definition,
    // the sharing plane, and the compute environment, job queue and service environment
    // beside them.
    (
        crate::state::provisioner::BATCH_SIGNING_NAME,
        "Batch",
        SdkDiagnostic::Attempts,
    ),
    // The Amazon Bedrock AgentCore control plane's SDK names it `BedrockAgentCoreControl` —
    // that model's own `sdkId` (`Bedrock AgentCore Control`,
    // `smithy_query(query="service_info")` on that service's model) with its spaces closed
    // up, exactly as Auto Scaling's above is. The shape is the ATTEMPT-counting one, as the
    // recorded `ResourceStatusReason` of an `AWS::BedrockAgentCore::GatewayRateLimit` scoped
    // by dimension keys a limit of the same gateway already holds carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check `bedrock-agentcore-control__\
    // cloudformation.deploy-duplicate-gateway-rate-limit-dimension-keys-rejected-and-rolled-\
    // back`, whose reason reads `<the service's sentence> (Service: BedrockAgentCoreControl,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)` with `HandlerErrorCode:
    // AlreadyExists`, the class that type's provider puts such a refusal in
    // ([`crate::state::provisioner::Provisioner::handler_error_class`]). This signing name is
    // shared with the AgentCore DATA plane, which no type of this emulator's registry is a
    // resource of, so every provider call over it is this control plane's; the RESOURCE
    // POLICY's provider words another shape and names its client differently, which is
    // recorded per provider ([`SDK_PROVIDER_SHAPES`], [`SDK_PROVIDER_SERVICE_NAMES`]).
    ("bedrock-agentcore", "BedrockAgentCoreControl", SdkDiagnostic::Attempts),
    // Amazon Braket's SDK names it by that model's own `sdkId` (`Braket`), and words its
    // diagnostic with the refused OPERATION and that service's error code in it, as the
    // recorded `ResourceStatusReason` of a failed `AWS::Braket::SpendingLimit` carries it (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `braket__cloudformation.deploy-braket-spendinglimit-simulator-device-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Braket; Operation: CreateSpendingLimit; Status Code: 400; Error Code:
    // ValidationException; Request ID: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`).
    ("braket", "Braket", SdkDiagnostic::Operation),
    // AWS Budgets' SDK names it by that model's own `sdkId` (`Budgets`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an `AWS::Budgets::Budget`
    // whose declared period that service refuses carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `budgets__cloudformation.deploy-budgets-budget-invalid-time-period-rejected-rollback`,
    // whose reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Budgets, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The two resource types this emulator provisions over
    // this signing name are both that service's ([`crate::state::provisioner::budgets`]).
    ("budgets", "Budgets", SdkDiagnostic::Attempts),
    // AWS Clean Rooms' SDK names it `CleanRooms` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::CleanRooms::PrivacyBudgetTemplate` declaring a second differential-privacy budget
    // for a collaboration that already holds one carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cleanrooms__cloudformation.deploy-cfn-cleanrooms-\
    // second-differential-privacy-budget-template-rejected`, whose reason reads `<the service's
    // sentence> (Service: CleanRooms, Status Code: 409, Request ID: …) (SDK Attempt Count: …)`
    // with `HandlerErrorCode: AlreadyExists`, the class that type's provider puts such a refusal
    // in ([`crate::state::provisioner::Provisioner::handler_error_class`])). Every type this
    // emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::cleanrooms_estate`] and
    // [`crate::state::provisioner::cleanrooms_tables`]).
    ("cleanrooms", "CleanRooms", SdkDiagnostic::Attempts),
    // Clean Rooms ML's SDK names it `CleanRoomsMl` — that model's own `sdkId` (`CleanRoomsML`,
    // `smithy_query(query="service_info")` on that service's model) written with a lower-case
    // final letter, which is the client name its SDK carries. The shape is the ATTEMPT-counting
    // one, as the recorded `ResourceStatusReason` of an `AWS::CleanRoomsML::TrainingDataset`
    // whose Glue table's Amazon S3 location holds nothing carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `cleanroomsml__cloudformation.deploy-cfn-cleanroomsml-training-dataset-empty-s3-location-rejected`,
    // whose reason reads `<the service's sentence> (Service: CleanRoomsMl, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)` with `HandlerErrorCode: InvalidRequest`).
    ("cleanrooms-ml", "CleanRoomsMl", SdkDiagnostic::Attempts),
    // Amazon CloudFront's SDK names it by that model's own `sdkId` (`CloudFront`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::CloudFront::Distribution` whose `DefaultCacheBehavior` names a cache policy that
    // does not exist carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudfront.deploy-cloudfront-1-distribution-nonexistent-cache-policy-rejected-rolls-back`,
    // whose reason quotes the service's sentence followed by the SDK's envelope for the 404 —
    // `(Service: CloudFront, Status Code: 404, Request ID: …)` — with
    // `HandlerErrorCode: InvalidRequest`, the class that type's provider puts a refusal naming a
    // resource the DECLARATION references in ([`cloudfront_resources::handler_error_class`]).
    // Every type this emulator provisions over this signing name is that service's
    // ([`provisioning::cloudfront_resources`] and the modules beside it).
    ("cloudfront", "CloudFront", SdkDiagnostic::Attempts),
    // AWS CodeArtifact's SDK names it `Codeartifact` — that model's own
    // `awsService.cloudFormationName` (`smithy_query(query="service_info")` on that service's
    // model: `sdkId: "codeartifact"`, `cloudFormationName: Codeartifact`), the lower-cased
    // `sdkId` with its initial capitalised. The shape is the ATTEMPT-counting one, as the
    // recorded `ResourceStatusReason` of an `AWS::CodeArtifact::PackageGroup` whose declared
    // `Pattern` that service does not accept as a package group's identifier carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__codeartifact.deploy-codeartifact-packagegroup-invalid-pattern-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Codeartifact, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The three resource types this emulator provisions
    // over this signing name are all that service's
    // ([`crate::state::provisioner::codeartifact_package_groups`] and the domain and repository
    // arms beside it).
    (
        crate::state::provisioner::CODEARTIFACT_SIGNING_NAME,
        "Codeartifact",
        SdkDiagnostic::Attempts,
    ),
    // AWS CodeConnections' SDK names it by that model's own `sdkId` (`CodeConnections`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the one naming
    // the refused OPERATION and that service's error code, as the recorded
    // `ResourceStatusReason` of an `AWS::CodeConnections::Host` whose declared
    // `ProviderEndpoint` is no URL carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__codeconnections.cfn-\
    // codeconnections-host-invalid-provider-endpoint-rejected-and-rolled-back`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service:
    // CodeConnections; Operation: CreateHost; Status Code: 400; Error Code: ValidationException;
    // Request ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). Both resource types
    // this emulator provisions over this signing name are that service's
    // ([`crate::state::provisioner::codeconnections_resources`]).
    (
        crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_SIGNING_NAME,
        "CodeConnections",
        SdkDiagnostic::Operation,
    ),
    // The EARLIER endpoint of that same API has an SDK client of its own, which names it
    // `CodeStarConnections` — that model's own `sdkId` (`CodeStar connections`,
    // `smithy_query(query="service_info")` on that service's model) written as one word. The
    // shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::CodeStarConnections::Connection` whose declared `ProviderType` is outside that
    // endpoint's value set carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__codestar-connections.deploy-cfn-codestarconnections-connection-\
    // invalid-provider-type-rejected`, whose reason reads `Resource handler returned message:
    // "<the service's sentence> (Service: CodeStarConnections, Status Code: 400, Request ID: …)
    // (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: GeneralServiceException)`) — so
    // the two endpoints of one API are reported in DIFFERENT shapes, each its own SDK's. The one
    // resource type this emulator provisions over this signing name is that endpoint's
    // ([`crate::state::provisioner::codestarconnections_resources`]).
    (
        crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_SIGNING_NAME,
        "CodeStarConnections",
        SdkDiagnostic::Attempts,
    ),
    // AWS CodeBuild's SDK names it by that model's own `sdkId` (`CodeBuild`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry, so the name is its signing
    // name (`codebuild`) only by coincidence of spelling. The shape is the bare ENVELOPE, with
    // no attempt count after it, as the recorded `ResourceStatusReason` of an
    // `AWS::CodeBuild::Project` whose declared `Environment.ComputeType` is outside the set
    // that member admits carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__codebuild.deploy-cfn-codebuild-project-invalid-compute-type-\
    // rejected`, whose reason reads `Resource handler returned message: "<the service's
    // sentence> (Service: CodeBuild, Status Code: 400, Request ID: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)` — where AWS CodeDeploy's below carries `(SDK Attempt
    // Count: …)` past the closing parenthesis). The three resource types this emulator
    // provisions over this signing name are all that service's
    // ([`crate::state::provisioner::create_codebuild_report_group`] and the project and fleet
    // arms beside it).
    (
        crate::state::provisioner::CODEBUILD_SIGNING_NAME,
        "CodeBuild",
        SdkDiagnostic::Envelope,
    ),
    // AWS CodeDeploy's SDK names it by that model's own `sdkId` (`CodeDeploy`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry, so the name is its signing
    // name (`codedeploy`) only by coincidence of spelling. The shape is the ATTEMPT-counting
    // one, as the recorded `ResourceStatusReason` of an `AWS::CodeDeploy::DeploymentGroup`
    // whose declared `ServiceRoleArn` names a role that service cannot assume carries it (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, check `cloudformation__codedeploy__\
    // iam.deploy-cfn-codedeploy-deploymentgroup-invalid-role-rejected`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: CodeDeploy,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The three resource types this emulator provisions
    // over this signing name are all that service's
    // ([`crate::state::provisioner::create_codedeploy_deployment_group`] and the application
    // and deployment-configuration arms beside it).
    (
        crate::state::provisioner::CODEDEPLOY_SIGNING_NAME,
        "CodeDeploy",
        SdkDiagnostic::Attempts,
    ),
    // AWS CodePipeline's SDK names it by that model's own `sdkId` (`CodePipeline`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::CodePipeline::Pipeline` whose declared service role that service cannot assume
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__codepipeline.deploy-codepipeline-pipeline-unassumable-role-rolled-back`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: CodePipeline, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: GeneralServiceException)`). Every type this
    // emulator provisions over this signing name is that service's
    // (`crate::state::provisioner`'s pipeline, custom-action-type and webhook arms).
    ("codepipeline", "CodePipeline", SdkDiagnostic::Attempts),    // Amazon Cognito user pools' SDK names it `CognitoIdentityProvider` — that model's own
    // `sdkId` (`Cognito Identity Provider`, `smithy_query(query="service_info")` on that
    // service's model) written as one word, which is the client name its SDK carries; it is
    // neither its signing name (`cognito-idp`) nor the `cloudFormationName` the type names of
    // its resources carry (`Cognito`). The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::Cognito::UserPool` whose
    // `VerificationMessageTemplate.EmailMessage` omits the code placeholder that member's
    // pattern requires carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__cognito-idp.cfn-user-pool-verification-message-template-\
    // email-message-invalid-pattern-rejected`, whose reason reads `Resource handler returned
    // message: "<the service's sentence> (Service: CognitoIdentityProvider, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). Every type this emulator provisions over this signing name is that
    // service's ([`provisioning::cognito_user_pool`] and the user-pool group arm beside it).
    ("cognito-idp", "CognitoIdentityProvider", SdkDiagnostic::Attempts),
    // AWS Glue DataBrew's SDK names it `DataBrew` — that model's own `sdkId` (`DataBrew`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry, so the name is neither its
    // signing name (`databrew`) nor that name initial-capped. The shape is the ATTEMPT-counting
    // one, as the recorded `ResourceStatusReason` of an `AWS::DataBrew::Job` declared as a
    // profile job with no output location, and of an `AWS::DataBrew::Project` over a dataset
    // whose object does not exist, each carry it (`Resource handler returned message: "<the
    // service's sentence> (Service: DataBrew, Status Code: 400, Request ID: …) (SDK Attempt
    // Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). Every resource type this
    // emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::databrew_resources`]).
    (
        crate::state::provisioner::databrew_resources::DATABREW_SIGNING_NAME,
        "DataBrew",
        SdkDiagnostic::Attempts,
    ),
    // Amazon DataZone's SDK names it `DataZone` — that model's own `sdkId` (`DataZone`,
    // `smithy_query(query="service_info")` on that service's model), which is also the middle
    // segment of the type names of its resources, so the name is neither its signing name
    // (`datazone`) nor that name initial-capped. The shape is the ATTEMPT-counting one, as the
    // recorded `ResourceStatusReason` of an `AWS::DataZone::ProjectProfile` declared against a
    // domain whose version does not serve that API family carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__datazone.deploy-datazone-project-\
    // profile-v1-domain-rejected-v2-round-trips`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: DataZone, Status Code: 400, Request
    // ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
    // Every type this emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::datazone_resources`]).
    (
        crate::state::provisioner::datazone_resources::DATAZONE_SIGNING_NAME,
        "DataZone",
        SdkDiagnostic::Attempts,
    ),
    // Amazon Data Lifecycle Manager's SDK names it `Dlm` — that model's own `sdkId` (`DLM`) with
    // only the initial capitalised, exactly as Amazon RDS's and Amazon EC2's below are — and
    // words the ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an
    // `AWS::DLM::LifecyclePolicy` whose declared execution role names a principal in another
    // account carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__dlm.deploy-cfn-dlm-lifecyclepolicy-cross-account-role-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service: Dlm,
    // Status Code: 403, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: AccessDenied)`). The one resource type this emulator provisions over
    // this signing name is that service's ([`provisioner::dlm_lifecycle_policies`]).
    ("dlm", "Dlm", SdkDiagnostic::Attempts),
    // AWS Deadline Cloud's SDK names it `Deadline` — that model's own `sdkId` (`deadline`,
    // `smithy_query(query="service_info")` on that service's model) with a capital initial, which
    // is also the `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::Deadline::MeteredProduct` declared with a product id that service's published catalog
    // holds no row for carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__deadline__ec2.deploy-deadline-metered-product-unsupported-product-id-\
    // rejected-and-rolled-back`, whose reason reads `<the service's sentence> (Service: Deadline,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)`). Both resource types this
    // emulator provisions over this signing name are that service's
    // ([`crate::state::provisioner::deadline_resources`]).
    (
        crate::state::provisioner::deadline_resources::DEADLINE_SIGNING_NAME,
        "Deadline",
        SdkDiagnostic::Attempts,
    ),
    // The Amazon Web Services DevOps Agent control plane's SDK names it `DevOpsAgent` — that
    // model's own `sdkId` (`DevOps Agent`, `smithy_query(query="service_info")` on that
    // service's model) written as one word, which is neither its signing name (`aidevops`) nor
    // that name initial-capped. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::DevOpsAgent::Association` whose assumable role's trust
    // policy that service will not assume under carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__devops-agent.deploy-devopsagent-\
    // association-untrusted-role-rejected-and-rolled-back`, whose reason quotes `<the
    // provider's and the service's sentence> (Service: DevOpsAgent, Status Code: 400, Request
    // ID: …) (SDK Attempt Count: …)`). The three resource types this emulator provisions over
    // this signing name are all that service's ([`provisioner::devops_agent_resources`]).
    (
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_SIGNING_NAME,
        "DevOpsAgent",
        SdkDiagnostic::Attempts,
    ),
    // Amazon EC2's SDK names it by that model's own `sdkId` (`EC2`,
    // `smithy_query(query="service_info")` on that service's model) written as one word with a
    // capital initial, exactly as Amazon RDS's below is, and words the diagnostic with the
    // refused call's error CODE and the PROXY it was made through — as the recorded
    // `ResourceStatusReason` of an `AWS::EC2::LaunchTemplate` whose declared name Amazon EC2
    // already holds a template under carries it (in the behavioral corpus, check
    // `cloudformation__ec2.deploy-ec2-launch-template-duplicate-name-rejected`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service: Ec2;
    // Status Code: 400; Error Code: InvalidLaunchTemplateName.AlreadyExistsException; Request
    // ID: …; Proxy: null)" (RequestToken: …, HandlerErrorCode: AlreadyExists)`). Every type
    // this emulator provisions over this signing name is that service's.
    ("ec2", "Ec2", SdkDiagnostic::Proxied),
    // Amazon ECS's SDK names it `AmazonECS` — the name that service's own SDK client carries,
    // which is neither its signing name (`ecs`) nor its `sdkId` (`ECS`, with
    // `cloudFormationName: ECS`, `smithy_query(query="service_info")` on that service's model)
    // — and words the PROXIED shape, naming the error code the call was refused with and
    // closing with the proxy it was made through, exactly as Amazon EC2's above does. Read from
    // the recorded `ResourceStatusReason` of an `AWS::ECS::TaskDefinition` whose declared
    // Fargate task size that service has no configuration for (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `cloudformation__ecs.deploy-ecs-task-definition-invalid-fargate-cpu-rejected`, whose
    // reason quotes `<the provider's and the service's sentence> (Service: AmazonECS; Status
    // Code: 400; Error Code: ClientException; Request ID: …; Proxy: null)`). Every type this
    // emulator provisions over this signing name is that service's (the task definition, the
    // cluster and its capacity providers, the service and its task sets).
    ("ecs", "AmazonECS", SdkDiagnostic::Proxied),
    // Amazon EFS's SDK names it `Efs` — that model's own `sdkId` (`EFS`,
    // `smithy_query(query="service_info")` on that service's model) with only the initial
    // capitalised, exactly as Amazon EC2's above and Amazon EMR's below are. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an `AWS::EFS::FileSystem`
    // whose declared policy that service refuses for its lockout safety check carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__efs.deploy-cfn-efs-file-system-policy-lockout-rejected`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service: Efs, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). The file system's and the access point's providers word it; the MOUNT
    // TARGET's words no diagnostic for a refusal of any other class, which is recorded per
    // provider ([`SDK_PROVIDER_SHAPES`]).
    (
        super::efs_resources::EFS_SIGNING_NAME,
        "Efs",
        SdkDiagnostic::Attempts,
    ),
    // Amazon EKS's SDK names it `Eks` — that model's own `sdkId` (`EKS`,
    // `smithy_query(query="service_info")` on that service's model) with only the initial
    // capitalised, exactly as Amazon EC2's above and Amazon EFS's and Amazon EMR's beside it
    // are. The shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::EKS::Cluster` whose declared subnets cannot place a control plane in two
    // Availability Zones carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__eks.deploy-cfn-cluster-single-az-subnets-rejected`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service: Eks, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). Every type this emulator provisions over this signing name is that
    // service's (the cluster, its add-on and node group, an access entry and a pod identity
    // association).
    (
        crate::state::provisioner::EKS_SIGNING_NAME,
        "Eks",
        SdkDiagnostic::Attempts,
    ),
    // Amazon ElastiCache's SDK names it `ElastiCache` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "ElastiCache"`,
    // `cloudFormationName: ElastiCache`), which is also the middle segment of the type names
    // of its resources. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::ElastiCache::CacheCluster` declaring a snapshot
    // setting its Memcached engine takes none of carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__elasticache.deploy-memcached-\
    // cachecluster-configuration-endpoint-snapshot-retention-rejected`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: ElastiCache,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The four resource types this emulator provisions
    // over this signing name are all that service's ([`provisioner::elasticache_caches`] and
    // the arms beside it).
    (
        crate::state::provisioner::elasticache_caches::ELASTICACHE_SIGNING_NAME,
        "ElastiCache",
        SdkDiagnostic::Attempts,
    ),
    // AWS Elastic Beanstalk's SDK names it `ElasticBeanstalk` — that model's own
    // `awsService.cloudFormationName`, which is its `sdkId` (`Elastic Beanstalk`,
    // `smithy_query(query="service_info")` on that service's model) with the space closed up,
    // as the name its SDK client carries. The shape is the ATTEMPT-counting one, as the
    // recorded `ResourceStatusReason` of an `AWS::ElasticBeanstalk::Environment` naming a
    // solution stack that service does not publish carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__elasticbeanstalk.deploy-\
    // elasticbeanstalk-environment-invalid-solution-stack-rejected-and-rolled-back`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // ElasticBeanstalk, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The four resource types this
    // emulator provisions over this signing name are all that service's
    // ([`create_eb_application`] and the arms beside it).
    (
        crate::state::provisioner::ELASTIC_BEANSTALK_SIGNING_NAME,
        "ElasticBeanstalk",
        SdkDiagnostic::Attempts,
    ),
    // Elastic Load Balancing v2's SDK names it `ElasticLoadBalancingV2` — that model's own
    // `awsService.cloudFormationName`, which is also the name its SDK client carries
    // (`smithy_query(query="service_info")`: `sdkId: "Elastic Load Balancing v2"`,
    // `cloudFormationName: ElasticLoadBalancingV2`). The four resource types this emulator
    // provisions over this signing name are all that service's
    // ([`provisioning::elastic_load_balancing`]), and the shape is the bare ENVELOPE, with no
    // attempt count after it, as the recorded `ResourceStatusReason` of an
    // `AWS::ElasticLoadBalancingV2::ListenerRule` whose priority the listener already
    // evaluates a rule at carries it (`"<the service's sentence> (Service:
    // ElasticLoadBalancingV2, Status Code: 400, Request ID: …)"`, where Amazon Route 53's
    // below carries `(SDK Attempt Count: …)` past the closing parenthesis). The LOAD
    // BALANCER's and the TARGET GROUP's own providers word the ATTEMPT-counting shape, which is
    // recorded per provider ([`SDK_PROVIDER_SHAPES`]).
    (
        "elasticloadbalancing",
        "ElasticLoadBalancingV2",
        SdkDiagnostic::Envelope,
    ),
    // Amazon EMR's SDK names it `Emr` — that model's own `sdkId` (`EMR`,
    // `smithy_query(query="service_info")` on that service's model) with only the initial
    // capitalised, exactly as Amazon RDS's and Amazon EC2's below and above are — and words the
    // ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an
    // `AWS::EMR::SecurityConfiguration` whose declared document that service will not store
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__emr.deploy-emr-security-configuration-malformed-json-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service: Emr,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). Every type this emulator provisions over this
    // signing name is that service's (the cluster, the security configuration, the Studio and a
    // Studio's session mapping).
    ("elasticmapreduce", "Emr", SdkDiagnostic::Attempts),
    // Amazon EMR Serverless' SDK names it `EmrServerless` — that model's own `sdkId`
    // (`EMR Serverless`, `smithy_query(query="service_info")` on that service's model) written as
    // one word with only each part's initial capitalised, exactly as Amazon EMR's above is — and
    // words the ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an
    // `AWS::EMRServerless::Application` whose declared `ReleaseLabel` names no release that
    // service offers carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__emr-serverless.deploy-cfn-emrserverless-application-invalid-release-\
    // label-rejected`, whose reason reads `Resource handler returned message: "Invalid request
    // provided: <the service's sentence> (Service: EmrServerless, Status Code: 400, Request ID: …)
    // (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The one type
    // this emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::emr_serverless_applications`]).
    (
        crate::state::provisioner::emr_serverless_applications::EMRSERVERLESS_SIGNING_NAME,
        "EmrServerless",
        SdkDiagnostic::Attempts,
    ),
    // Amazon EMR on EKS' SDK names it `EmrContainers` — that model's own `sdkId` (`EMR
    // containers`, `smithy_query(query="service_info")` on that service's model) written as one
    // word with only each part's initial capitalised, exactly as Amazon EMR's and Amazon EMR
    // Serverless' above are, and neither its signing name (`emr-containers`) nor the
    // `EMRContainers` its resource type is spelled with. It words the PROXIED shape, naming the
    // error code the call was refused with and closing with the proxy it was made through,
    // exactly as Amazon EC2's and Amazon ECS's below do. The one type this emulator provisions
    // over this signing name is that service's
    // ([`crate::state::provisioner::emr_containers_virtual_clusters`]).
    (
        crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_SIGNING_NAME,
        "EmrContainers",
        SdkDiagnostic::Proxied,
    ),
    ("es", "OpenSearch", SdkDiagnostic::Attempts),
    // Amazon EventBridge's SDK names it `EventBridge` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is neither its
    // signing name (`events`) nor the `Events` its resource types are spelled with. The shape
    // is the ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::Events::ApiDestination` whose declared `ConnectionArn` names a connection that
    // service does not hold carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__events.deploy-cfn-events-api-\
    // destination-nonexistent-connection-rejected`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: EventBridge, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: NotFound)` —
    // that provider MAPS this service's missing-resource exception, which is why the class is
    // the one that code falls in; the RULE's provider maps nothing and is recorded closing
    // under the class for a service that failed instead
    // ([`crate::state::provisioner::Provisioner::handler_error_class`])). Every type this
    // emulator provisions over this signing name is that service's (the rule, the event bus
    // and the grant on one, the connection, the api destination, the archive and the global
    // endpoint).
    ("events", "EventBridge", SdkDiagnostic::Attempts),
    // Amazon Data Firehose's SDK names it `Firehose` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "Firehose"`), which
    // is neither its signing name (`firehose`) nor the `KinesisFirehose` its resource types are
    // spelled with. The shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason`
    // of an `AWS::KinesisFirehose::DeliveryStream` whose declared `Lambda` processor carries no
    // `LambdaArn` parameter carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__firehose__lambda__s3.deploy-cfn-lambda-processor-missing-lambdaarn-\
    // rejected`, whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: Firehose, Status Code: 400, Request ID: …, Extended Request ID: …) (SDK Attempt
    // Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`), and its answers carry an
    // EXTENDED request id beside the request id ([`SDK_EXTENDED_REQUEST_ID_SERVICES`]). The one
    // resource type this emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::data_and_storage::create_delivery_stream`] and the update
    // beside it).
    (
        crate::state::provisioner::FIREHOSE_SIGNING_NAME,
        "Firehose",
        SdkDiagnostic::Attempts,
    ),
    // AWS Fault Injection Service's SDK names it `Fis` — that model's own
    // `awsService.cloudFormationName` (`smithy_query(query="service_info")` on that service's
    // model: `sdkId: "fis"`, `cloudFormationName: Fis`), which is the signing name with its
    // initial capitalised and is also the middle segment of the type names of its resources.
    // The shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::FIS::ExperimentTemplate` whose declared action names an `actionId` that service's
    // action catalogue does not hold carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__fis.deploy-fis-experiment-\
    // template-invalid-action-id-rejected-rollback`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: Fis, Status Code: 404, Request ID:
    // …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: NotFound)`). Both resource
    // types this emulator provisions over this signing name are that service's
    // ([`crate::state::provisioner::application_services::create_experiment_template`] and
    // [`crate::state::provisioner::fis_target_account_configurations`]).
    (
        crate::state::provisioner::FIS_SIGNING_NAME,
        "Fis",
        SdkDiagnostic::Attempts,
    ),
    // Amazon GameLift Servers' SDK names it `GameLift` — that model's own `sdkId`, which is
    // also the `cloudFormationName` its resource types are spelled with
    // (`smithy_query(query="service_info")` on that service's model). The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::GameLift::Script` declared with no runtime version carries it (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check `cloudformation__gamelift__iam__\
    // s3.deploy-gamelift-script-missing-nodejs-version-rejected-and-rolled-back`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service: GameLift,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). Both resource types this emulator provisions over
    // this signing name are that service's ([`provisioner::gamelift_resources`]).
    ("gamelift", "GameLift", SdkDiagnostic::Attempts),
    // AWS Global Accelerator's SDK names it `AWSGlobalAccelerator` — the name that service's
    // own SDK client carries, which is neither its signing name (`globalaccelerator`) nor its
    // `sdkId` (`Global Accelerator`, `smithy_query(query="service_info")` on that service's
    // model). The shape is the PROXIED one, naming the error code and closing with the proxy
    // the call was made through, as the recorded `ResourceStatusReason` of an
    // `AWS::GlobalAccelerator::Listener` whose declared port range names its ports the wrong way
    // round carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__globalaccelerator.cfn-globalaccelerator-listener-invalid-port-range-\
    // rejected-and-rolled-back`, whose reason reads `Resource handler returned message: "<the
    // service's sentence> (Service: AWSGlobalAccelerator; Status Code: …; Error Code: …;
    // Request ID: …; Proxy: null)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The
    // four resource types this emulator provisions over this signing name are all that
    // service's ([`crate::state::provisioner::global_accelerator`]).
    (
        "globalaccelerator",
        "AWSGlobalAccelerator",
        SdkDiagnostic::Proxied,
    ),
    ("iam", "Iam", SdkDiagnostic::Attempts),
    // The IAM Identity Center IDENTITY STORE's SDK names it `Identitystore` — that model's own
    // `sdkId` (`identitystore`, `smithy_query(query="service_info")` on that service's model)
    // with its initial capitalised, which is the client name its SDK carries and is neither the
    // `IdentityStore` its resource types are spelled with nor the signing name as it stands.
    // The shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::IdentityStore::Group` whose declared display name the store already holds a group
    // under carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__identitystore.deploy-identitystore-group-duplicate-display-name-\
    // rejected`, whose reason reads `Resource handler returned message: "Resource of type
    // 'AWS::IdentityStore::Group' with identifier '<the service's sentence> (Service:
    // Identitystore, Status Code: 400, Request ID: …) (SDK Attempt Count: …)' already exists."
    // (RequestToken: …, HandlerErrorCode: AlreadyExists)`). The two resource types this emulator
    // provisions over this signing name are both that service's
    // ([`crate::state::provisioning::identitystore_resources`]).
    (
        crate::state::provisioning::identitystore_resources::IDENTITYSTORE_SIGNING_NAME,
        "Identitystore",
        SdkDiagnostic::Attempts,
    ),
    // AWS IoT's SDK names it `IoT` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` its resource types are spelled with, so the name is neither its
    // signing name (`iot`) nor that name initial-capped. The shape is the one that names the
    // refused OPERATION and that service's error code, as the recorded `ResourceStatusReason`
    // of an `AWS::IoT::Stream` whose declared file names an Amazon S3 object the role cannot
    // get carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__iam__iot__s3.cfn-iot-stream-nonexistent-s3-object-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service: IoT;
    // Operation: CreateStream; Status Code: 401; Error Code: UnauthorizedException; Request ID:
    // …)" (RequestToken: …, HandlerErrorCode: …)`). Only the arms that NAME their calls carry
    // it ([`provisioning::iot_ota_resources`]); this service's other providers here make their
    // calls without naming the operation, so none of them gains a diagnostic from this row.
    ("iot", "IoT", SdkDiagnostic::Operation),
    // AWS IoT SiteWise's SDK names it `IoTSiteWise` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` its resource types are spelled with, so the name is neither its
    // signing name (`iotsitewise`) nor that name initial-capped. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::IoTSiteWise::AssetModel` whose attribute default value contradicts its declared data
    // type carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__iotsitewise.cfn-iotsitewise-asset-model-invalid-attribute-default-value-\
    // rejected`, whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: IoTSiteWise, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The one resource type this emulator
    // provisions over this signing name is that service's
    // ([`provisioner::iotsitewise_asset_models`]).
    ("iotsitewise", "IoTSiteWise", SdkDiagnostic::Attempts),
    // Amazon MSK's SDK names it `Kafka` — that model's own `sdkId` (`Kafka`,
    // `smithy_query(query="service_info")` on that service's model), which is the signing name
    // with its initial capitalised rather than the `MSK` its resource types are spelled with.
    // The shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::MSK::ServerlessCluster` declared without SASL/IAM authentication and of an
    // `AWS::MSK::Configuration` naming an unsupported Apache Kafka version each carry it (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, checks
    // `cloudformation__kafka.deploy-cfn-msk-serverless-cluster-rejects-iam-auth-disabled` and
    // `cloudformation__kafka.deploy-msk-configuration-invalid-kafka-version-rejected-and-\
    // rolled-back`, whose reasons read `Resource handler returned message: "[ClientRequestToken:
    // …] <the service's sentence> (Service: Kafka, Status Code: 400, Request ID: …) (SDK Attempt
    // Count: …)…" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). Every type this
    // emulator provisions over this signing name is that service's (the two cluster types, the
    // configuration and the policy attached to a cluster).
    ("kafka", "Kafka", SdkDiagnostic::Attempts),
    // Amazon Kinesis Data Streams' SDK names it `Kinesis` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` its resource types are spelled with. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::Kinesis::ResourcePolicy` whose declared document grants another service's actions
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__kinesis.deploy-cfn-kinesis-resourcepolicy-foreign-service-action-\
    // rejected`, whose reason quotes `<the service's sentence> (Service: Kinesis, Status Code:
    // 400, Request ID: …, Extended Request ID: …)`), and its answers carry an EXTENDED request
    // id beside the request id ([`SDK_EXTENDED_REQUEST_ID_SERVICES`]). Every type this emulator
    // provisions over this signing name is that service's (the data stream, the delivery
    // channel, the registered consumer and the resource policy).
    (
        crate::state::provisioner::KINESIS_SIGNING_NAME,
        "Kinesis",
        SdkDiagnostic::Attempts,
    ),
    // Lake Formation's SDK names it `LakeFormation` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` its resource types are spelled with. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::LakeFormation::DataCellsFilter` declared without a row predicate carries it (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, check `cloudformation__glue__\
    // lakeformation.deploy-cfn-lakeformation-datacellsfilter-missing-row-filter-rolled-back`,
    // whose reason quotes `<the service's sentence> (Service: LakeFormation, Status Code:
    // 400, Request ID: …) (SDK Attempt Count: …)`). Every type this emulator provisions over
    // this signing name is that service's (the two permission types and the data cells
    // filter).
    ("lakeformation", "LakeFormation", SdkDiagnostic::Attempts),
    ("lambda", "Lambda", SdkDiagnostic::Attempts),
    // AWS License Manager's SDK names it `LicenseManager` — that model's own `sdkId` (`License
    // Manager`, `smithy_query(query="service_info")` on that service's model) written as one
    // word, exactly as Amazon CloudWatch Logs's below is — so the name is neither its signing
    // name (`license-manager`) nor that name initial-capped. The shape is the ATTEMPT-counting
    // one, the one the providers of this generation word. The three resource types this emulator
    // provisions over this signing name are all that service's
    // ([`crate::state::provisioner::license_manager`]).
    (
        crate::state::provisioner::license_manager::LICENSE_MANAGER_SIGNING_NAME,
        "LicenseManager",
        SdkDiagnostic::Attempts,
    ),
    // Amazon CloudWatch Logs's SDK names it by that model's own `sdkId` (`CloudWatch Logs`,
    // `smithy_query(query="service_info")` on that service's model) written as one word,
    // exactly as Application Auto Scaling's above is. Its diagnostic is worded for a refusal
    // of the REQUEST and for no other class ([`SdkDiagnostic::EnvelopeOnRefusedRequest`]),
    // which is what the recorded `ResourceStatusReason` of each class of failure of its types
    // reports: an `AWS::Logs::MetricFilter` whose declared pattern that service cannot read,
    // and an `AWS::Logs::SubscriptionFilter` whose declared Lambda destination may not be
    // invoked, each carry `"… (Service: CloudWatchLogs, Status Code: 400, Request ID: …)"`
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, checks
    // `cloudformation__lambda__logs.cfn-logs-subscription-filter-missing-permission-rejected-at-create`
    // among them), where a log group whose name is already taken and a filter whose declared
    // group is not there carry that service's own sentence alone. The four resource types
    // this emulator provisions over this signing name are all that service's
    // ([`provisioning::logs_resources`]).
    (
        "logs",
        "CloudWatchLogs",
        SdkDiagnostic::EnvelopeOnRefusedRequest,
    ),
    // Amazon Location Service's SDK names it `Location` — that model's own `sdkId`, which is
    // also the `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model: `sdkId: "Location"`,
    // `cloudFormationName: Location`), so the name is neither the signing name (`geo`) nor
    // that name initial-capped. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::Location::RouteCalculator` whose declared
    // `DataSource` is outside the providers that member admits carries it (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check `cloudformation__location.deploy-location-\
    // routecalculator-unsupported-data-source-rejected-and-rolled-back`, whose reason reads
    // `Resource handler returned message: "Invalid request provided: <the service's sentence>
    // (Service: Location, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The seven resource types this
    // emulator provisions over this signing name are all that service's
    // ([`crate::state::provisioner::location_resources`]).
    (
        crate::state::provisioner::location_resources::LOCATION_SIGNING_NAME,
        "Location",
        SdkDiagnostic::Attempts,
    ),
    // AWS Elemental MediaConnect's SDK names it by that model's own `sdkId` (`MediaConnect`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry, and words its diagnostic with
    // the refused OPERATION and that service's error code in it — the shape AWS Elemental
    // MediaConvert's SDK below words, read from the recorded `ResourceStatusReason` of an
    // `AWS::MediaConnect::FlowMediaStream` whose declared audio media stream states no attributes
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__mediaconnect.deploy-mediaconnect-audio-media-stream-without-attributes-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // MediaConnect; Operation: AddFlowMediaStreams; Status Code: 400; Error Code:
    // BadRequestException; Request ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
    // The ten resource types this emulator provisions over this signing name are all that
    // service's ([`provisioning::mediaconnect_resources`]).
    ("mediaconnect", "MediaConnect", SdkDiagnostic::Operation),
    // AWS Elemental MediaConvert's SDK names it by that model's own `sdkId`
    // (`MediaConvert`, `smithy_query(query="service_info")` on that service's model), which
    // is also the `cloudFormationName` the type names of its resources carry, and words its
    // diagnostic with the refused OPERATION and that service's error code in it, as the
    // recorded `ResourceStatusReason` of an `AWS::MediaConvert::CertificateAssociation` whose
    // declared certificate Certificate Manager never issued carries it (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check
    // `acm__cloudformation__mediaconvert.deploy-mediaconvert-certificateassociation-unknown-certificate-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: MediaConvert; Operation: AssociateCertificate; Status Code: 404; Error Code:
    // NotFoundException; Request ID: …)" (RequestToken: …, HandlerErrorCode: NotFound)`). Its
    // three TRANSCODING types are provisioned by a provider that words another shape, which is
    // recorded per provider ([`SDK_PROVIDER_SHAPES`]).
    ("mediaconvert", "MediaConvert", SdkDiagnostic::Operation),
    // Amazon MemoryDB's SDK names it `MemoryDb` — that model's own `sdkId` (`MemoryDB`,
    // `smithy_query(query="service_info")` on that service's model) written as the client name
    // its SDK carries, with only the initial of each word capitalised, exactly as Amazon MQ's
    // below is; the name is therefore neither the signing name (`memorydb`) nor the
    // `cloudFormationName` the type names of its resources carry (`MemoryDB`). The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an `AWS::MemoryDB::User`
    // whose declared password is shorter than that service's own bound carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__ec2__memorydb.deploy-memorydb-user-password-too-short-rejected`, whose
    // reason reads `<the service's sentence> (Service: MemoryDb, Status Code: 400, Request ID:
    // …) (SDK Attempt Count: …)`). Every resource type this emulator provisions over this
    // signing name is that service's — the two configuration groups
    // ([`crate::state::provisioner::memorydb_groups`]) and the access-control pair
    // ([`crate::state::provisioner::memorydb_access`]).
    (
        crate::state::provisioner::memorydb_groups::MEMORYDB_SIGNING_NAME,
        "MemoryDb",
        SdkDiagnostic::Attempts,
    ),
    // Amazon CloudWatch's SDK names it `AmazonCloudWatch` — the name the SDK client of that
    // service's own query-era surface carries, which is neither its signing name
    // (`monitoring`) nor its `sdkId` (`CloudWatch`,
    // `smithy_query(query="service_info")` on that service's model). The shape is the PROXIED
    // one, naming the error code the call was refused with and closing with the proxy the
    // request was made through, as the recorded `ResourceStatusReason` of an
    // `AWS::CloudWatch::CompositeAlarm` whose `AlarmRule` references an alarm that does not
    // exist carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudwatch.deploy-cloudwatch-1-alarm-rename-replaces-and-dangling-composite-rejected`,
    // whose reason carries `Error Code: ValidationError` beside the ARN of the missing alarm).
    // The error code in it is the LEGACY query code that `awsQueryCompatible` service reports
    // for the class, which is what a client of it branches on
    // ([`in_process_calls::call_query_compatible_json_rpc`]). Every type this emulator
    // provisions over this signing name is that service's (the two alarm types, the dashboard
    // and the metric stream), and the METRIC ALARM's own provider words another shape under
    // another name, which is recorded per provider ([`SDK_PROVIDER_SHAPES`],
    // [`SDK_PROVIDER_SERVICE_NAMES`]).
    (
        crate::state::provisioner::CLOUDWATCH_SIGNING_NAME,
        "AmazonCloudWatch",
        SdkDiagnostic::Proxied,
    ),
    // Amazon MQ's SDK names it `Mq` — that model's own `sdkId` (`mq`,
    // `smithy_query(query="service_info")` on that service's model) written as the client name
    // its SDK carries, with only its initial capitalised, exactly as Amplify UI Builder's above
    // is; the name is therefore neither the signing name as it is signed (`mq`) nor the
    // `cloudFormationName` the type names of its resources carry (`AmazonMQ`). The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an `AWS::AmazonMQ::Broker`
    // and of an `AWS::AmazonMQ::Configuration` declaring an engine version that service does not
    // offer for the declared engine carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, checks `cloudformation__mq.deploy-amazonmq-broker-engine-\
    // version-rejected-then-config-association-verified` and
    // `cloudformation__mq.deploy-amazonmq-configuration-invalid-engine-version-rejected`, whose
    // reasons read `Resource handler returned message: "<the service's sentence> (Service: Mq,
    // Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: …)`). The two resource types this emulator provisions over this signing
    // name are both that service's — the broker
    // ([`crate::state::provisioner::create_mq_broker`]) and the configuration
    // ([`crate::state::provisioner::create_mq_configuration`]).
    (
        crate::state::provisioner::MQ_SIGNING_NAME,
        "Mq",
        SdkDiagnostic::Attempts,
    ),
    // Neptune Analytics' SDK names it `NeptuneGraph` — that model's own `sdkId`
    // (`Neptune Graph`) written as one word, exactly as Application Auto Scaling's above is —
    // and words the ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an
    // `AWS::NeptuneGraph::Graph` whose declared provisioned memory is below that service's
    // minimum carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__ec2__neptune-graph.deploy-neptune-graph-provisioned-memory-out-of-range-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: NeptuneGraph, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
    ("neptune-graph", "NeptuneGraph", SdkDiagnostic::Attempts),
    // AWS HealthOmics' SDK names it `Omics` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the middle
    // segment of the type names of its resources, and is neither its signing name spelled
    // differently nor its ARN namespace. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::Omics::SequenceStore` declared under a name an existing
    // store already holds carries it (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__omics.deploy-sequence-store-duplicate-name-rejected`, whose reason
    // reads `<the service's sentence> (Service: Omics, Status Code: 400, Request ID: …) (SDK
    // Attempt Count: …)` with `HandlerErrorCode: AlreadyExists`, the class that type's provider
    // puts such a refusal in
    // ([`crate::state::provisioner::Provisioner::handler_error_class`]). Every resource type this
    // emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::omics_resources`] and
    // [`crate::state::provisioner::omics_run_groups`]).
    (
        crate::state::provisioner::omics_run_groups::OMICS_SIGNING_NAME,
        "Omics",
        SdkDiagnostic::Attempts,
    ),
    // Amazon Polly's SDK names it by that model's own `sdkId` (`Polly`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type name of its lexicon carries, and words its diagnostic with
    // the refused OPERATION and that service's error code in it, as the recorded
    // `ResourceStatusReason` of a failed `AWS::Polly::Lexicon` carries it (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__polly.cfn-polly-lexicon-invalid-pls-content-rejected`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service: Polly;
    // Operation: PutLexicon; Status Code: 400; Error Code: InvalidLexiconException; Request ID:
    // …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The one resource type this
    // emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::polly_lexicons`]).
    ("polly", "Polly", SdkDiagnostic::Operation),
    // AWS Resource Access Manager's SDK names it `Ram` — that model's own `sdkId` (`RAM`)
    // written with the initial capitalised, exactly as Amazon RDS's below is — and words the
    // ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an `AWS::RAM::Permission`
    // whose declared resource type takes no customer managed permission carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check `cloudformation__ram.deploy-ram-\
    // permission-resource-type-rejected`, whose reason reads `Resource handler returned message:
    // "<the service's sentence> (Service: Ram, Status Code: 400, Request ID: …) (SDK Attempt
    // Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The three resource types
    // this emulator provisions over this signing name are all that service's
    // ([`crate::state::provisioner::ram_resource_sharing`]).
    (
        crate::state::provisioner::ram_resource_sharing::RAM_SIGNING_NAME,
        "Ram",
        SdkDiagnostic::Attempts,
    ),
    // Amazon RDS's SDK names it by that model's own `sdkId` (`RDS`) written as one word with
    // a capital initial, and words the ATTEMPT-counting shape — the envelope and then how many
    // attempts the SDK made at the call — which is what the recorded `ResourceStatusReason` of
    // every one of its refused types reads (in the behavioral corpus
    // `simparity-behavioral-aws-v1`): an `AWS::RDS::DBSubnetGroup` whose subnets lie in two
    // different VPCs (check
    // `cloudformation__ec2__rds.deploy-cfn-rds-db-subnet-group-cross-vpc-subnets-rejected`), an
    // `AWS::RDS::DBInstance` declaring an engine version that service publishes none of (check
    // `cloudformation__rds.cfn-rds-instance-invalid-engine-version-rejected-and-rolled-back`)
    // and a parameter group of either level whose declared family is none it publishes (checks
    // `cloudformation__rds.deploy-cfn-rds-db-parameter-group-invalid-family-rejected-and-\
    // rolled-back` and
    // `cloudformation__rds.deploy-rds-db-cluster-parameter-group-invalid-family-rejected`),
    // each reading `<the service's sentence> (Service: Rds, Status Code: 400, Request ID: …)
    // (SDK Attempt Count: …)`. So this is the shape every RECORDED provider of this service
    // words, which is why it is the service's entry rather than a row per provider
    // ([`SDK_PROVIDER_SHAPES`]).
    //
    // The DB subnet group's own reason is what this entry read `SdkDiagnostic::Envelope` from
    // before, through the single-AZ check beside it
    // (`cloudformation__ec2__rds.cfn-rds-db-subnet-group-single-az-rejected-negative`): that
    // check asserts only that the reason CONTAINS `(Service: Rds` and the coverage sentence, so
    // it evidences the envelope the shape opens with and says nothing about what follows the
    // call's id — where the reasons above state the count explicitly.
    ("rds", "Rds", SdkDiagnostic::Attempts),
    // Amazon Redshift's SDK names it `Redshift` — that model's own `sdkId` (`Redshift`), which
    // is also the `cloudFormationName` the type names of its resources carry
    // (`smithy_query(query="service_info")` on that service's model) — and words the
    // ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an
    // `AWS::Redshift::ClusterParameterGroup` whose declared `ParameterGroupFamily` that
    // service publishes no engine version for carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `cloudformation__redshift.cfn-redshift-clusterparametergroup-invalid-family-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: Redshift, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: GeneralServiceException)`). Every resource type this
    // emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::redshift_parameter_groups`] and the arms beside it), and
    // the diagnostic is the SDK's rather than one provider's, so it travels with every call
    // they make — the cluster's and the subnet group's among them.
    (
        crate::state::provisioner::REDSHIFT_SIGNING_NAME,
        "Redshift",
        SdkDiagnostic::Attempts,
    ),
    // Amazon Redshift Serverless' SDK names it `RedshiftServerless` — that model's own `sdkId`
    // (`Redshift Serverless`) written as one word, exactly as Neptune Analytics' above is —
    // and words the ATTEMPT-counting shape, as the recorded `ResourceStatusReason` of an
    // `AWS::RedshiftServerless::Workgroup` whose declared base capacity that service refuses
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__ec2__redshift-serverless.\
    // deploy-redshift-serverless-workgroup-invalid-base-capacity-rejected`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service:
    // RedshiftServerless, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
    (
        crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_SIGNING_NAME,
        "RedshiftServerless",
        SdkDiagnostic::Attempts,
    ),
    // Recycle Bin's SDK names it `Rbin` — that model's own `sdkId` (`rbin`) with the initial
    // capitalised, exactly as Amazon RDS's above is — and words the ATTEMPT-counting shape, as
    // the recorded `ResourceStatusReason` of an `AWS::Rbin::Rule` whose retention period is
    // longer than the resource type it retains supports carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `cloudformation__rbin.deploy-rbin-rule-retention-period-over-one-year-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Rbin, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`).
    ("rbin", "Rbin", SdkDiagnostic::Attempts),
    // Amazon Web Services Resource Explorer's SDK names it `ResourceExplorer2` — that model's
    // own `sdkId` (`Resource Explorer 2`, `smithy_query(query="service_info")` on that service's
    // model) without the spaces, exactly as Amazon Route 53's below is — so the name is neither
    // its signing name (`resource-explorer-2`) nor that name initial-capped. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an
    // `AWS::ResourceExplorer2::View` whose declared `Filters.FilterString` carries free-form text
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__resource-explorer-2.deploy-rex-view-free-text-filter-string-rejected`,
    // whose reason reads `Resource handler returned message: "Could not create the view: <the
    // service's sentence> (Service: ResourceExplorer2, Status Code: 400, Request ID: …) (SDK
    // Attempt Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). Every resource
    // type this emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::resource_explorer`]).
    (
        crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_SIGNING_NAME,
        "ResourceExplorer2",
        SdkDiagnostic::Attempts,
    ),
    // Amazon Route 53's SDK names it by its `sdkId` without the space, exactly as
    // Application Auto Scaling's does (`smithy_query(query="service_info")`: `sdkId:
    // "Route 53"`). The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::Route53::RecordSet` whose declared zone Route 53
    // does not hold carries it (`(Service: Route53, Status Code: 404, Request ID: …) (SDK
    // Attempt Count: …)`).
    ("route53", "Route53", SdkDiagnostic::Attempts),
    ("s3", "S3", SdkDiagnostic::Attempts),
    // S3 Files' SDK names it by that model's own `sdkId` (`S3Files`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // namespace segment its resource types are spelled with. The shape is the ATTEMPT-counting
    // one, as the recorded `ResourceStatusReason` of an `AWS::S3Files::FileSystem` declared
    // over a bucket whose object versioning is suspended carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `cloudformation__s3files.deploy-s3files-filesystem-unversioned-bucket-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // S3Files, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The four resource types this emulator provisions
    // over this signing name are all that service's
    // ([`crate::state::provisioning::s3files_resources`]).
    (
        super::s3files_resources::S3FILES_SIGNING_NAME,
        "S3Files",
        SdkDiagnostic::Attempts,
    ),
    // Amazon S3 Tables' SDK names it by that model's own `sdkId` (`S3Tables`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // namespace segment its resource types are spelled with, so the name is not its signing
    // name (`s3tables`, which is what the arms below call with). The shape is the
    // ATTEMPT-counting one, as it is for the two sibling bucket families whose handlers are the
    // same generation — Amazon S3's own above and S3 Files' just before — and the recorded
    // `ResourceStatusReason` of a stack whose declared table bucket name that service refuses
    // carries the diagnostic inside the quoted handler message rather than the service's
    // sentence alone. The five resource types this emulator provisions over this signing name
    // are all that service's ([`crate::state::provisioner::s3_table_buckets`]).
    ("s3tables", "S3Tables", SdkDiagnostic::Attempts),
    // Amazon S3 Vectors' SDK names it by that model's own `sdkId` (`S3Vectors`,
    // `smithy_query(query="service_info")` on that service's model), the third bucket family
    // beside the two above, and words the same ATTEMPT-counting shape for the same reason: the
    // recorded `ResourceStatusReason` of a stack whose declared vector bucket name that service
    // refuses carries the diagnostic inside the quoted handler message. The two resource types
    // this emulator provisions over this signing name are all that service's
    // ([`crate::state::provisioner::network_and_delivery`]).
    ("s3vectors", "S3Vectors", SdkDiagnostic::Attempts),
    // AWS Secrets Manager's SDK names it `SecretsManager` — that model's own `sdkId` (`Secrets
    // Manager`, `smithy_query(query="service_info")` on that service's model) written as one
    // word, which is also the `cloudFormationName` the type names of its resources carry. The
    // shape is the bare ENVELOPE, with no attempt count after it, as the recorded
    // `ResourceStatusReason` of an `AWS::SecretsManager::ResourcePolicy` whose declared document
    // grants public access while the declaration asks for those to be blocked carries it (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check `secretsmanager.deploy-cfn-public-\
    // resource-policy-rejected-by-block-public-policy-and-rolled-back`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: SecretsManager,
    // Status Code: 400, Request ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
    // The three resource types this emulator provisions over this signing name are all that
    // service's ([`provisioning::secretsmanager_secret`],
    // [`provisioning::secretsmanager_resource_policy`] and
    // [`provisioning::secretsmanager_rotation_schedule`]); the ROTATION SCHEDULE's own provider
    // and the SECRET's own provider each word the ATTEMPT-counting shape, which is recorded per
    // provider ([`SDK_PROVIDER_SHAPES`]).
    (
        SECRETSMANAGER_SIGNING_NAME,
        "SecretsManager",
        SdkDiagnostic::Envelope,
    ),
    // The AWS Serverless Application Repository's SDK names it
    // `ServerlessApplicationRepository` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is neither its
    // signing name (`serverlessrepo`) nor the middle segment of the type name of its resource
    // (`ServerlessRepo`). The shape is the one naming the refused OPERATION and that service's
    // error code, as the recorded `ResourceStatusReason` of an
    // `AWS::ServerlessRepo::Application` whose declared `Name` is outside the character class an
    // application name is keyed by carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__serverlessrepo.deploy-cfn-\
    // serverlessrepo-application-invalid-name-rejected`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: ServerlessApplicationRepository;
    // Operation: CreateApplication; Status Code: 400; Error Code: BadRequestException; Request
    // ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The one resource type this
    // emulator provisions over this signing name is that service's
    // ([`crate::state::provisioner::serverlessrepo_applications`]).
    (
        crate::state::provisioner::serverlessrepo_applications::SERVERLESSREPO_SIGNING_NAME,
        "ServerlessApplicationRepository",
        SdkDiagnostic::Operation,
    ),
    // AWS Cloud Map's SDK names it by that model's own `sdkId` (`ServiceDiscovery`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the
    // ATTEMPT-counting one, as Amazon Route 53's above is — the two services' resource handlers
    // are the same generation — and the five resource types this emulator provisions over this
    // signing name are all that service's ([`provisioning::service_discovery`]).
    (
        "servicediscovery",
        "ServiceDiscovery",
        SdkDiagnostic::Attempts,
    ),
    // Amazon SNS's SDK names it `Sns` — that model's own `sdkId` (`SNS`,
    // `smithy_query(query="service_info")` on that service's model) written with only its
    // initial capitalised, which is the name its SDK client carries, exactly as Amazon SQS's
    // below is. The shape is the ATTEMPT-counting one, as the recorded `ResourceStatusReason`
    // of an `AWS::SNS::Topic` whose create the stack's service role is not authorized to make
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__iam__sns.sns-topic-handler-permission-role-deploys-then-denies-\
    // without-create-permission`, whose reason reads `Resource handler returned message: "<the
    // service's sentence> (Service: Sns, Status Code: 403, Request ID: …) (SDK Attempt Count:
    // …)" (RequestToken: …, HandlerErrorCode: AccessDenied)`). Every resource type this
    // emulator provisions over this signing name is that service's (a topic, its subscriptions
    // and the two policy types, [`crate::state::provisioner::application_services`]'s topic
    // arms).
    ("sns", "Sns", SdkDiagnostic::Attempts),
    // Amazon SQS's SDK names it `Sqs` — that model's own `sdkId` (`SQS`,
    // `smithy_query(query="service_info")` on that service's model) written with only its
    // initial capitalised, which is the name its SDK client carries, exactly as AWS Step
    // Functions' below is. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::SQS::Queue` whose create the stack's service role is
    // not authorized to make carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__iam__sqs__ssm.cdk-deploy-role-\
    // arn-stays-the-stacks-role-for-later-deploys`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: Sqs, Status Code: 403, Request ID:
    // …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: AccessDenied)`). The two
    // resource types this emulator provisions over this signing name are both that service's
    // ([`crate::state::provisioner::application_services`]'s queue and queue-policy arms).
    ("sqs", "Sqs", SdkDiagnostic::Attempts),
    // AWS Systems Manager's SDK names it `Ssm` — that model's own `sdkId` (`SSM`,
    // `smithy_query(query="service_info")` on that service's model) written with only its
    // initial capitalised, exactly as Amazon SNS's and Amazon SQS's above are. The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an `AWS::SSM::Document`
    // whose declared `Name` carries a prefix that service reserves, and of an
    // `AWS::SSM::Association` whose `ScheduleExpression` states no schedule form that service
    // runs, both carry it (in the behavioral corpus `simparity-behavioral-aws-v1`, checks
    // `cloudformation__ssm.cfn-ssm-document-reserved-name-prefix-rejected` and
    // `cloudformation__ssm.cfn-ssm-association-invalid-schedule-expression-rejected-rolls-back`,
    // whose reasons read `Resource handler returned message: "Invalid request provided: <the
    // service's sentence> (Service: Ssm, Status Code: 400, Request ID: …) (SDK Attempt Count:
    // …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). Every resource type this
    // emulator provisions over this signing name is that service's — the parameter, the
    // document, the association, the maintenance window and its targets and tasks, the ops item,
    // the patch baseline and the resource policy.
    (
        crate::state::provisioner::SSM_SIGNING_NAME,
        "Ssm",
        SdkDiagnostic::Attempts,
    ),
    // AWS End User Messaging SMS and Voice' SDK names it `PinpointSmsVoiceV2` — that model's
    // own `sdkId` (`Pinpoint SMS Voice V2`, `smithy_query(query="service_info")` on that
    // service's model) written as its SDK client is, which is NOT the signing name the
    // request was signed with (`sms-voice`). The shape is the ATTEMPT-counting one, as the
    // recorded `ResourceStatusReason` of an `AWS::SMSVOICE::ConfigurationSet` naming a
    // protect configuration that service never minted carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__pinpoint-sms-voice-v2.deploy-\
    // cloudformation-smsvoice-configurationset-invalid-protect-configuration-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: PinpointSmsVoiceV2, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: NotFound)`). The seven resource types this emulator
    // provisions over this signing name are all that service's
    // ([`crate::state::provisioner::sms_voice`]).
    ("sms-voice", "PinpointSmsVoiceV2", SdkDiagnostic::Attempts),
    // AWS Step Functions' SDK names it `Sfn` — that model's own `sdkId` (`SFN`,
    // `smithy_query(query="service_info")` on that service's model) written as its SDK client
    // is, which is NOT the signing name the request was signed with (`states`) nor the service
    // shape's own name. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::StepFunctions::StateMachine` whose declared Amazon
    // States Language definition that service refuses carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, checks
    // `cloudformation__stepfunctions.deploy-cdk-choice-default-unknown-state-rejected` and
    // `cloudformation__stepfunctions.deploy-pass-state-with-next-and-end-together-rejected-\
    // at-stack-create`, whose reasons read `Resource handler returned message: "<the service's
    // sentence> (Service: Sfn, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`), which is the shape that service's
    // refusals carry wherever they are relayed. The three resource types this emulator
    // provisions over this signing name are all that service's
    // ([`provisioning::step_functions_state_machine`] and
    // [`provisioning::step_functions_versions_and_aliases`]).
    ("states", "Sfn", SdkDiagnostic::Attempts),
    // Amazon Translate's SDK names it `Translate` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also its
    // `awsService.cloudFormationName` and the middle segment of the type names of its
    // resources. It words its diagnostic with the refused OPERATION and that service's error
    // code in it, as the recorded `ResourceStatusReason` of a failed
    // `AWS::Translate::ParallelData` carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__s3__translate.deploy-translate-\
    // parallel-data-missing-s3-key-rejected-and-rolled-back`, whose reason reads `<the
    // service's sentence> (Service: Translate; Operation: CreateParallelData; Status Code: 400;
    // Error Code: InvalidRequestException; Request ID: …)` with `HandlerErrorCode:
    // InvalidRequest`). Both resource types this emulator provisions over this signing name are
    // that service's ([`crate::state::provisioner::translate_resources`]).
    (
        crate::state::provisioner::translate_resources::TRANSLATE_SIGNING_NAME,
        "Translate",
        SdkDiagnostic::Operation,
    ),
    // AWS Transfer Family's SDK names it `Transfer` — that model's own `sdkId`, which is also
    // its `awsService.cloudFormationName` and the middle segment of the type names of its
    // resources (`smithy_query(query="service_info")` on that service's model: `sdkId:
    // "Transfer"`, `cloudFormationName: Transfer`) — so the name is its signing name
    // (`transfer`) initial-capped. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::Transfer::Connector` whose declared
    // `SftpConfig.TrustedHostKeys` carry a host key algorithm that service does not accept
    // carries it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__transfer.deploy-transfer-connector-invalid-trusted-host-key-\
    // algorithm-rejected`, whose reason reads `Resource handler returned message: "<the
    // service's sentence> (Service: Transfer, Status Code: 400, Request ID: …) (SDK Attempt
    // Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The five resource
    // types this emulator provisions over this signing name are all that service's
    // ([`crate::state::provisioner::transfer_resources`] and the server arms beside them).
    (
        crate::state::provisioner::TRANSFER_SIGNING_NAME,
        "Transfer",
        SdkDiagnostic::Attempts,
    ),
    // Amazon VPC Lattice's SDK names it `VpcLattice` — that model's own
    // `awsService.cloudFormationName` (`smithy_query(query="service_info")` on that service's
    // model: `sdkId: "VPC Lattice"`, `cloudFormationName: VpcLattice`), which is the name its
    // SDK client carries. The shape is the ATTEMPT-counting one, as the recorded
    // `ResourceStatusReason` of an `AWS::VpcLattice::AccessLogSubscription` whose declared
    // destination log group does not exist carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__logs__vpc-lattice.deploy-\
    // vpclattice-access-log-subscription-missing-log-group-rejected`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: VpcLattice,
    // Status Code: 404, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: NotFound)`). That is also the shape the recorded reason of an
    // `AWS::VpcLattice::ResourceConfiguration` whose declared `PortRanges` entry names a range
    // that service refuses carries (check `cloudformation__ec2__vpc-lattice.deploy-\
    // vpclattice-resource-configuration-invalid-port-range-rejected-and-rolled-back`, whose
    // reason closes `(SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). Every resource type this emulator provisions over this signing name
    // is that service's ([`provisioner::vpc_lattice`] and
    // [`provisioner::vpc_lattice_resources`]).
    (
        crate::state::provisioner::vpc_lattice::VPC_LATTICE_SIGNING_NAME,
        "VpcLattice",
        SdkDiagnostic::Attempts,
    ),
    // AWS WAF's SDK names it `Wafv2` — that model's own `sdkId` (`WAFV2`,
    // `smithy_query(query="service_info")` on that service's model) written with only its
    // initial capitalised, which is the client name its SDK carries, exactly as Amplify UI
    // Builder's above is: the name is therefore neither the signing name (`wafv2`) nor the
    // `cloudFormationName` the type names of its resources carry (`WAFv2`). The shape is the
    // ATTEMPT-counting one, as the recorded `ResourceStatusReason` of an `AWS::WAFv2::WebACL`
    // whose `Rules` declare two rules at ONE `Priority` carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `apigateway__cloudformation__wafv2.deploy-webacl-\
    // duplicate-rule-priority-rejected-and-rolls-back-the-whole-stack`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: Wafv2, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). Every resource type this emulator provisions over this signing name is
    // that service's: the four WAFv2 ENTITY types and the web ACL ASSOCIATION, whose calls
    // [`provisioner`] makes on this one name.
    (
        crate::state::provisioner::WAFV2_SIGNING_NAME,
        "Wafv2",
        SdkDiagnostic::Attempts,
    ),
    // AWS X-Ray's SDK names it by that model's own `sdkId` (`XRay`,
    // `smithy_query(query="service_info")` on that service's model), which is also the
    // `cloudFormationName` the type names of its resources carry. The shape is the bare
    // ENVELOPE, with no attempt count after it, as the recorded `ResourceStatusReason` of an
    // `AWS::XRay::Group` whose declared filter expression that service refuses carries it (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `xray.deploy-group-via-cloudformation-invalid-filter-expression-rejected`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service: XRay,
    // Status Code: 400, Request ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`).
    // The two resource types this emulator provisions over this signing name are both that
    // service's ([`provisioner::xray_groups`] and the sampling-rule arms of
    // [`provisioner::platform_services`]).
    ("xray", "XRay", SdkDiagnostic::Envelope),
];

/// The SDK service NAME and diagnostic shape for a call on a signing name SEVERAL services
/// share, keyed by the OPERATION the provider's refused call named.
///
/// [`SDK_SERVICE_NAMES`] above is keyed by SIGNING NAME, which identifies the service for
/// every signing name one service owns. The Bedrock family's does not: Amazon Bedrock's own
/// control plane, the Bedrock Agent build-time plane and the Bedrock Agent RUNTIME plane all
/// sign `bedrock` while each serves its own endpoint and carries its own `sdkId`, so which
/// name the SDK of the refused call states is decided by the OPERATION that was called rather
/// than by the signing name. A row here answers for that call and nothing else, so no other
/// claimant of the shared name gains a diagnostic from it.
///
/// Read only where the caller NAMED the operation
/// ([`in_process_calls::call_rest_json_named`]), which is what says which of the services
/// sharing the name was called.
const SDK_SHARED_NAME_SERVICES: &[(&str, &str, &str, SdkDiagnostic)] = &[
    // The Amazon Web Services Agent Registry CONTROL plane, which shares the signing name
    // `agent-registry` with that family's DATA plane, named by that model's own `sdkId`
    // VERBATIM, the spaces included (`Agent Registry Control`,
    // `smithy_query(query="service_info")` on that service's model), wording its diagnostic with
    // the refused OPERATION and that service's error code in it — read from the recorded
    // `ResourceStatusReason` of an `AWS::AgentRegistry::RegistryRecord` declared in a registry
    // that does not exist (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `agent-registry-control__cloudformation.deploy-agent-registry-record-nonexistent-\
    // registry-rejected`, whose handler reason reads `<the service's sentence> (Service: Agent
    // Registry Control; Operation: CreateRegistryRecord; Status Code: 404; Error Code:
    // ResourceNotFoundException; Request ID: …)`). One row per call the arms that provision that
    // family's two types make ([`provisioner::agent_registry_resources`]), so the data plane
    // gains no diagnostic from one of them; the rows beside the record's create word the shape
    // it words, a recording of one of them being what would correct them.
    (
        AGENT_REGISTRY_SIGNING_NAME,
        "CreateRegistry",
        AGENT_REGISTRY_CONTROL_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        AGENT_REGISTRY_SIGNING_NAME,
        "GetRegistry",
        AGENT_REGISTRY_CONTROL_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        AGENT_REGISTRY_SIGNING_NAME,
        "DeleteRegistry",
        AGENT_REGISTRY_CONTROL_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        AGENT_REGISTRY_SIGNING_NAME,
        "CreateRegistryRecord",
        AGENT_REGISTRY_CONTROL_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        AGENT_REGISTRY_SIGNING_NAME,
        "GetRegistryRecord",
        AGENT_REGISTRY_CONTROL_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        AGENT_REGISTRY_SIGNING_NAME,
        "DeleteRegistryRecord",
        AGENT_REGISTRY_CONTROL_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    // The Bedrock Agent RUNTIME plane, named by that model's own `sdkId` VERBATIM, the spaces
    // included (`Bedrock Agent Runtime`, `smithy_query(query="service_info")` on that
    // service's model), wording its diagnostic with the refused OPERATION and that service's
    // error code in it — read from the recorded `ResourceStatusReason` of an
    // `AWS::Bedrock::Session` whose declared encryption key names no key (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check `bedrock-agent-runtime__cloudformation.\
    // deploy-bedrock-agent-runtime-session-nonexistent-kms-key-rejected-and-rolled-back`,
    // whose handler reason reads `<the service's sentence> (Service: Bedrock Agent Runtime;
    // Operation: CreateSession; Status Code: 403; Error Code: AccessDeniedException; Request
    // ID: …)`). The rows beside the create are the same provider's other calls on a session
    // ([`provisioner::bedrock_sessions`]), which word the shape it words — a recording of one
    // of them is what would correct them.
    (
        "bedrock",
        "CreateSession",
        BEDROCK_AGENT_RUNTIME_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "GetSession",
        BEDROCK_AGENT_RUNTIME_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "UpdateSession",
        BEDROCK_AGENT_RUNTIME_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "EndSession",
        BEDROCK_AGENT_RUNTIME_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "DeleteSession",
        BEDROCK_AGENT_RUNTIME_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    // Amazon Bedrock Data Automation's BUILD-TIME plane, the fourth claimant of that signing
    // name, named by that model's own `sdkId` VERBATIM, the spaces included (`Bedrock Data
    // Automation`, `smithy_query(query="service_info")` on that service's model). The shape is
    // the one the family's other claimant above words — the refused OPERATION and that
    // service's error code inside the envelope — there being no recording of one of these calls
    // to word it otherwise; a recording of one is what would correct it. One row per call the
    // arms that provision this family's types make
    // ([`provisioner::bedrock_data_automation`]), so no other claimant of the shared name
    // gains a diagnostic from one of them.
    (
        "bedrock",
        "CreateBlueprint",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "GetBlueprint",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "UpdateBlueprint",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "DeleteBlueprint",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "CreateDataAutomationProject",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "GetDataAutomationProject",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "UpdateDataAutomationProject",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "DeleteDataAutomationProject",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "CreateDataAutomationLibrary",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "GetDataAutomationLibrary",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "UpdateDataAutomationLibrary",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "DeleteDataAutomationLibrary",
        BEDROCK_DATA_AUTOMATION_SDK_NAME,
        SdkDiagnostic::Operation,
    ),
    // The Bedrock Agent BUILD-TIME plane, the fifth claimant of that signing name, named by
    // that model's own `sdkId` with its space closed up ([`BEDROCK_AGENT_SDK_NAME`]), which is
    // the client name its SDK carries. The shape is the ATTEMPT-counting one, read from the
    // recorded `ResourceStatusReason` of an `AWS::Bedrock::Prompt` whose `DefaultVariant` names
    // none of its `Variants` (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `bedrock-agent__cloudformation.deploy-bedrock-agent-prompt-default-variant-not-in-\
    // variants-rejected-and-rolled-back`, whose handler reason reads `<the service's sentence>
    // (Service: BedrockAgent, Status Code: 400, Request ID: …) (SDK Attempt Count: …)`). One row
    // per call the arms that provision the prompt library and the resources OF a flow make
    // ([`provisioner::bedrock_prompts`], [`provisioner::bedrock_flow_versions`]), so no other
    // claimant of the shared name gains a diagnostic from one of them; the rows beside the
    // prompt's create word the shape it words, a recording of one of them being what would
    // correct them.
    (
        "bedrock",
        "CreatePrompt",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetPrompt",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "UpdatePrompt",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeletePrompt",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "CreatePromptVersion",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "CreateFlowVersion",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetFlowVersion",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeleteFlowVersion",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "CreateFlowAlias",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetFlowAlias",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "UpdateFlowAlias",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeleteFlowAlias",
        BEDROCK_AGENT_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    // The RETRIEVAL-INSTRUCTION calls of that same build-time plane
    // ([`provisioner::bedrock_retrieval_instructions`]). The client NAME is that model's own
    // `sdkId` verbatim, the space included ([`BEDROCK_AGENT_SDK_ID`]), and the shape is the
    // OPERATION-naming one — the shape the provider of this type's recorded refusal carries,
    // which is the one a provider built on the current SDK words rather than the
    // attempt-counting one the prompt library's older provider does. That is why these rows
    // carry a name and a shape of their own beside the prompt's above: which shape a refusal
    // takes is a fact of the PROVIDER that made the call, not of the service it was made
    // against. (The tagging calls that plane shares with every other claimant of the signing
    // name gain no row: which service answers one is not decidable from the operation.)
    (
        "bedrock",
        "CreateRetrievalInstruction",
        BEDROCK_AGENT_SDK_ID,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "GetRetrievalInstruction",
        BEDROCK_AGENT_SDK_ID,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "UpdateRetrievalInstruction",
        BEDROCK_AGENT_SDK_ID,
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock",
        "DeleteRetrievalInstruction",
        BEDROCK_AGENT_SDK_ID,
        SdkDiagnostic::Operation,
    ),
    // Amazon Bedrock's OWN control plane, named by that model's own `sdkId` (`Bedrock`,
    // `smithy_query(query="service_info")` on that service's model). The shape is the
    // ATTEMPT-counting one, read from the recorded `ResourceStatusReason` of an
    // `AWS::Bedrock::IntelligentPromptRouter` whose declared response-quality difference that
    // service does not accept and of an `AWS::Bedrock::EnforcedGuardrailConfiguration` naming a
    // guardrail it does not hold (in the behavioral corpus `simparity-behavioral-aws-v1`, the
    // checks `bedrock__cloudformation.deploy-intelligent-prompt-router-response-quality-\
    // difference-rejected` and `bedrock__cloudformation.deploy-enforced-guardrail-\
    // configuration-cfn-rejects-unknown-guardrail`, whose handler reasons read `<the service's
    // sentence> (Service: Bedrock, Status Code: 400, Request ID: …) (SDK Attempt Count: …)` and
    // the same with `Status Code: 404`). One row per call the arms that provision the rest of
    // that control plane's estate make ([`provisioner::bedrock_control_plane`]), so no other
    // claimant of the shared signing name gains a diagnostic from one of them.
    (
        "bedrock",
        "CreateGuardrailVersion",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    ("bedrock", "GetGuardrail", BEDROCK_SDK_NAME, SdkDiagnostic::Attempts),
    (
        "bedrock",
        "DeleteGuardrail",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "PutEnforcedGuardrailConfiguration",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "ListEnforcedGuardrailsConfiguration",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeleteEnforcedGuardrailConfiguration",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "PutResourcePolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetResourcePolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeleteResourcePolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "CreateAutomatedReasoningPolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetAutomatedReasoningPolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "UpdateAutomatedReasoningPolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeleteAutomatedReasoningPolicy",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "CreateAutomatedReasoningPolicyVersion",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "CreatePromptRouter",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetPromptRouter",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeletePromptRouter",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    // ...and the three calls the APPLICATION INFERENCE PROFILE arms make
    // ([`provisioner::bedrock_inference_profiles`]), read from the recorded
    // `ResourceStatusReason` of an `AWS::Bedrock::ApplicationInferenceProfile` whose declared
    // `ModelSource.CopyFrom` names no model that service holds (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `bedrock__cloudformation.deploy-application-\
    // inference-profile-absent-model-source-rejected-and-rolled-back`, whose handler reason
    // reads `Model not found. (Service: Bedrock, Status Code: 404, Request ID: …) (SDK Attempt
    // Count: …)` with `HandlerErrorCode: NotFound`) — the same attempt-counting shape every
    // other call of that control plane carries.
    (
        "bedrock",
        "CreateInferenceProfile",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "GetInferenceProfile",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "bedrock",
        "DeleteInferenceProfile",
        BEDROCK_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    // Amazon SES MAIL MANAGER, the fourth claimant of the `ses` signing name — which Amazon
    // SES's classic surface, its v2 surface and this one share — named by that model's own
    // `sdkId` (`MailManager`, `smithy_query(query="service_info")` on that service's model).
    // The shape is the ATTEMPT-counting one, read from the recorded `ResourceStatusReason` of
    // an `AWS::SES::MailManagerAddressList` whose `AddressListName` another resource of the
    // same stack already took (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__mailmanager.deploy-mailmanager-duplicate-address-list-name-rejected`,
    // whose reason carries `<the service's sentence> (Service: MailManager, Status Code: 409,
    // Request ID: …) (SDK Attempt Count: …)`). One row per call the arms that provision that
    // family's types make ([`provisioner::ses_mail_manager`]), so no other claimant of the
    // shared name gains a diagnostic from one of them.
    (
        "ses",
        "CreateAddressList",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "GetAddressList",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "DeleteAddressList",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "CreateArchive",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "GetArchive",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "DeleteArchive",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "CreateRelay",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "GetRelay",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "DeleteRelay",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "CreateRuleSet",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "GetRuleSet",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "DeleteRuleSet",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "CreateTrafficPolicy",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "GetTrafficPolicy",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        "ses",
        "DeleteTrafficPolicy",
        MAIL_MANAGER_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    // AWS Service Catalog, whose signing name `servicecatalog` it shares with Service Catalog
    // AppRegistry (that model's own `sigv4Name` too, under its own `servicecatalog-appregistry`
    // endpoint prefix) — so which of the two the SDK of a refused call names is decided by the
    // OPERATION that was called, exactly as the Bedrock planes above are.
    //
    // Its SDK names it `ServiceCatalog` — that model's own `sdkId` (`Service Catalog`) written
    // as one word — and words the ATTEMPT-counting shape, as the recorded
    // `ResourceStatusReason` of an `AWS::ServiceCatalog::StackSetConstraint` whose declared
    // account list that service refuses carries it (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__servicecatalog.\
    // deploy-servicecatalog-stackset-constraint-account-list-rejected`, whose reason reads
    // `<the service's sentence> (Service: ServiceCatalog, Status Code: 400, Request ID: …)
    // (SDK Attempt Count: …)`). The rows beside the constraint's create are the other calls the
    // arms that provision that service's types make
    // ([`provisioner::service_catalog`] and the two governance modules beside it), which word
    // the shape it words — a recording of one of them is what would correct them.
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "CreateConstraint",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "UpdateConstraint",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DeleteConstraint",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DescribeConstraint",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "CreatePortfolio",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "UpdatePortfolio",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DeletePortfolio",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DescribePortfolio",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "CreateProduct",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "UpdateProduct",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DeleteProduct",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DescribeProductAsAdmin",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "AssociateProductWithPortfolio",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DisassociateProductFromPortfolio",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "ListPortfoliosForProduct",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "CreateServiceAction",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "UpdateServiceAction",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DeleteServiceAction",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DescribeServiceAction",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "AssociateServiceActionWithProvisioningArtifact",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "DisassociateServiceActionFromProvisioningArtifact",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
    (
        SERVICE_CATALOG_SIGNING_NAME,
        "ListServiceActionsForProvisioningArtifact",
        SERVICE_CATALOG_SDK_NAME,
        SdkDiagnostic::Attempts,
    ),
];

/// AWS Service Catalog's own signing name, read from the module that makes its calls so the
/// name those calls are signed under and the name this table is keyed by cannot drift apart.
const SERVICE_CATALOG_SIGNING_NAME: &str =
    crate::state::provisioner::service_catalog::SERVICE_CATALOG_SIGNING_NAME;

/// The name the SDK of AWS Service Catalog states for it, written once so the rows above cannot
/// spell it differently.
const SERVICE_CATALOG_SDK_NAME: &str = "ServiceCatalog";

/// The name the SDK of Amazon SES Mail Manager states for it, written once so the rows above
/// cannot spell it differently.
const MAIL_MANAGER_SDK_NAME: &str = "MailManager";

/// The name the SDK of Amazon Bedrock Data Automation states for it, written once so the rows
/// above cannot spell it differently.
const BEDROCK_DATA_AUTOMATION_SDK_NAME: &str = "Bedrock Data Automation";

/// The name the SDK of the Bedrock Agent runtime states for it, written once so the rows
/// above cannot spell it differently.
const BEDROCK_AGENT_RUNTIME_SDK_NAME: &str = "Bedrock Agent Runtime";

/// The name the SDK of the Bedrock Agent BUILD-TIME plane states for it, written once so the
/// rows above cannot spell it differently: `BedrockAgent`, that model's own `sdkId` with its
/// space closed up, which is the client name its SDK carries.
const BEDROCK_AGENT_SDK_NAME: &str = "BedrockAgent";

/// That same plane's `sdkId` VERBATIM, the space included (`Bedrock Agent`,
/// `smithy_query(query="service_info")` on that service's model), which is the name a provider
/// built on the current SDK states for it — the one the retrieval-instruction rows above carry.
const BEDROCK_AGENT_SDK_ID: &str = "Bedrock Agent";

/// The name the SDK of Amazon Bedrock's OWN control plane states for it, written once so the
/// rows above cannot spell it differently: `Bedrock`, that model's own `sdkId`.
const BEDROCK_SDK_NAME: &str = "Bedrock";

/// The signing name the two Amazon Web Services Agent Registry planes SHARE, and the name the
/// SDK of its CONTROL plane states for it — that model's own `sdkId` verbatim, the spaces
/// included. Both written once so the rows above cannot spell either differently.
const AGENT_REGISTRY_SIGNING_NAME: &str =
    crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_SIGNING_NAME;
const AGENT_REGISTRY_CONTROL_SDK_NAME: &str = "Agent Registry Control";

/// The service name and shape a call of `operation` on a SHARED signing name takes
/// ([`SDK_SHARED_NAME_SERVICES`]).
fn shared_name_service(
    signing_name: &str,
    operation: Option<&str>,
) -> Option<(&'static str, SdkDiagnostic)> {
    let operation = operation?;
    SDK_SHARED_NAME_SERVICES
        .iter()
        .find(|(name, called, _, _)| *name == signing_name && *called == operation)
        .map(|(_, _, service, shape)| (*service, *shape))
}

/// The SDK service NAME and diagnostic shape for a call on a signing name SEVERAL services
/// share whose SURFACES are bound under prefixes of their own, keyed by the prefix the
/// refused call's URI is below.
///
/// [`SDK_SHARED_NAME_SERVICES`] tells the claimants of a shared name apart by the OPERATION
/// that was called, which answers only where their operation names differ. The two API
/// Gateway control planes are not such a pair: the REST plane and the v2 plane each publish a
/// `CreateStage`, a `CreateDeployment`, a `CreateAuthorizer` and a `CreateModel`, so the name
/// of the call says nothing about which of them served it. The URI does: every operation of
/// the v2 model is bound below that model's own prefix
/// ([`crate::state::provisioner::APIGATEWAYV2_URI_PREFIX`]) and no operation of the REST
/// plane is, so a refused call made under it was that service's and the exception its SDK
/// raised names that service.
///
/// A row here is read BEFORE the signing-name entry, since it describes one particular
/// surface of a shared name where that entry describes the service the name resolves to
/// otherwise.
const SDK_SHARED_NAME_PREFIXES: &[(&str, &str, &str, SdkDiagnostic)] = &[
    // Amazon API Gateway v2's SDK names it `ApiGatewayV2` — that model's own `sdkId`
    // (`smithy_query(query="service_info")` on that service's model), which is also the name
    // the `AWS::ApiGatewayV2::*` type names carry — and words the ATTEMPT-counting shape,
    // where the REST plane's entry words the bare envelope: read from the recorded
    // `ResourceStatusReason` of an `AWS::ApiGatewayV2::Integration` whose `SQS-SendMessage`
    // subtype mapping leaves out a parameter that action requires (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `apigatewayv2__cloudformation__iam__sqs.deploy-\
    // cfn-apigatewayv2-integration-sqssendmessage-missing-messagebody-rejected`, whose reason
    // reads `Resource handler returned message: "<the service's sentence> (Service:
    // ApiGatewayV2, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`).
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        crate::state::provisioner::APIGATEWAYV2_URI_PREFIX,
        "ApiGatewayV2",
        SdkDiagnostic::Attempts,
    ),
];

/// The service name and shape a call made on `uri` over a SHARED signing name takes
/// ([`SDK_SHARED_NAME_PREFIXES`]), or `None` for a call on no such surface and for a caller
/// that states no URI — an RPC wire binds every operation of a service to one path, so the
/// path of such a call tells its claimants apart from nothing.
fn shared_name_service_at(
    signing_name: &str,
    uri: Option<&str>,
) -> Option<(&'static str, SdkDiagnostic)> {
    let uri = uri?;
    SDK_SHARED_NAME_PREFIXES
        .iter()
        .find(|(name, prefix, _, _)| *name == signing_name && uri_is_under(uri, prefix))
        .map(|(_, _, service, shape)| (*service, *shape))
}

/// The PROVIDERS of one SURFACE of a shared signing name whose own SDK client names the called
/// service differently from that surface's entry above, and whose exception words another
/// shape — keyed by the OPERATION the provider called.
///
/// [`SDK_SHARED_NAME_PREFIXES`] answers for the surface; a row here answers for one PROVIDER of
/// it, which is a per-TYPE artifact built against its own generation of that service's SDK, so
/// the name and the shape belong to the provider exactly as [`SDK_PROVIDER_SHAPES`] records for
/// a service whose name is not shared.
///
/// The `AWS::ApiGatewayV2::Api` type's provider is such a provider: it reports the v2 control
/// plane as `AmazonApiGatewayV2` and words the semicolon-separated PROXIED shape, where that
/// api's CHILDREN report `ApiGatewayV2` with an attempt count after the comma-separated
/// envelope. Read from the recorded `ResourceStatusReason` of an `AWS::ApiGatewayV2::Api` whose
/// declared `Body` produces import warnings with `FailOnWarnings` set (in the behavioral corpus
/// `simparity-behavioral-aws-v1`, check `apigatewayv2__cloudformation.deploy-apigatewayv2-cfn-\
/// failonwarnings-true-fails-create-on-import-warning`, whose reason quotes `<the service's
/// sentence> (Service: AmazonApiGatewayV2; Status Code: 400; Error Code: BadRequestException;
/// Request ID: …; Proxy: null) …`).
///
/// The two operations are the DEFINITION calls that provider makes, and only the v2 model
/// publishes them (the REST plane imports a definition through `ImportRestApi`/`PutRestApi`), so
/// an operation named here names no other claimant of the shared signing name. The VPC LINK's
/// create is the same: only the v2 model publishes a `CreateVpcLink` bound under that prefix.
const SDK_SURFACE_PROVIDERS: &[(&str, &str, &str, &str, SdkDiagnostic)] = &[
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        crate::state::provisioner::APIGATEWAYV2_URI_PREFIX,
        "ImportApi",
        APIGATEWAYV2_API_SDK_NAME,
        SdkDiagnostic::Proxied,
    ),
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        crate::state::provisioner::APIGATEWAYV2_URI_PREFIX,
        "ReimportApi",
        APIGATEWAYV2_API_SDK_NAME,
        SdkDiagnostic::Proxied,
    ),
    // The `AWS::ApiGatewayV2::VpcLink` type's provider is another such provider: it reports
    // the v2 control plane under that same name and words the semicolon-separated PROXIED
    // shape, where the surface's own entry carries the comma-separated envelope with an
    // attempt count. Read from the recorded `ResourceStatusReason` of an
    // `AWS::ApiGatewayV2::VpcLink` whose declared `SecurityGroupIds` belong to a VPC other
    // than its `SubnetIds` (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `apigatewayv2__cloudformation__ec2.deploy-apigatewayv2-vpclink-mismatched-vpc-\
    // security-group-rejected`, whose reason quotes `<the service's sentence> (Service:
    // AmazonApiGatewayV2; Status Code: 400; Error Code: BadRequestException; Request ID: …;
    // Proxy: null)`). The row is the MINTING call that provider makes, which is the one that
    // recording fixes the shape from; a call of its that names no operation takes the
    // surface's own shape.
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        crate::state::provisioner::APIGATEWAYV2_URI_PREFIX,
        "CreateVpcLink",
        APIGATEWAYV2_API_SDK_NAME,
        SdkDiagnostic::Proxied,
    ),
];

/// The name the `AWS::ApiGatewayV2::Api` and `AWS::ApiGatewayV2::VpcLink` providers' own SDK
/// clients report the v2 control plane under, written once so the rows above cannot spell it
/// differently.
const APIGATEWAYV2_API_SDK_NAME: &str = "AmazonApiGatewayV2";

/// The service name and shape the provider that called `operation` on the surface `uri` names
/// words ([`SDK_SURFACE_PROVIDERS`]), or `None` for a call no row names.
fn surface_provider(
    signing_name: &str,
    uri: Option<&str>,
    operation: Option<&str>,
) -> Option<(&'static str, SdkDiagnostic)> {
    let uri = uri?;
    let operation = operation?;
    SDK_SURFACE_PROVIDERS
        .iter()
        .find(|(name, prefix, called, _, _)| {
            *name == signing_name && *called == operation && uri_is_under(uri, prefix)
        })
        .map(|(_, _, _, service, shape)| (*service, *shape))
}

/// Whether `uri` is the path `prefix` names or one BELOW it.
///
/// Matched at a segment boundary, so a surface bound under `/v2` claims `/v2/apis` and
/// `/v2/apis?x=1` and not a sharing service's path that merely opens with those characters: a
/// URI prefix names a subtree of paths, not a string.
fn uri_is_under(uri: &str, prefix: &str) -> bool {
    uri.strip_prefix(prefix).is_some_and(|rest| {
        rest.is_empty() || rest.starts_with('/') || rest.starts_with('?')
    })
}

/// The PROVIDERS whose diagnostic shape differs from the one their service's entry above
/// carries, keyed by the OPERATION the provider's refused call named.
///
/// A resource provider is a per-TYPE artifact, built against whichever generation of its
/// service's SDK it was published with, so two providers of ONE service can word two shapes —
/// and the shape belongs to the provider, not to the service. Where a service's providers
/// disagree, its entry above carries one of them and the operations the other provider calls
/// are recorded here, each citing the recorded reason the shape was read from.
///
/// Read only where the caller NAMED the operation ([`in_process_calls::call_rest_json_named`]),
/// since that is what says which provider made the call; a call that names none takes its
/// service's own shape.
///
/// A row is per OPERATION rather than per recorded call, because the shape is the PROVIDER's:
/// one recorded reason fixes the shape for every call the provider that answered it makes, and
/// the rows below say which reason that was, so a later recording of another of those calls can
/// correct them.
const SDK_PROVIDER_SHAPES: &[(&str, &str, SdkDiagnostic)] = &[
    // The `AWS::CodeBuild::ReportGroup` provider words the ATTEMPT-counting shape, where that
    // service's entry above carries the bare envelope its PROJECT provider words. Read from the
    // recorded `ResourceStatusReason` of a report group whose declared `ExportConfig` asks for
    // an S3 export and names no destination (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__codebuild.deploy-cfn-codebuild-\
    // reportgroup-s3-export-without-destination-rejected`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: CodeBuild, Status Code: 400, Request
    // ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`,
    // against the project provider's own recorded reason, which closes on the envelope's
    // parenthesis). The other calls that provider makes word the shape it words.
    (
        crate::state::provisioner::CODEBUILD_SIGNING_NAME,
        "CreateReportGroup",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::CODEBUILD_SIGNING_NAME,
        "DeleteReportGroup",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::CODEBUILD_SIGNING_NAME,
        "BatchGetReportGroups",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::AppConfig::HostedConfigurationVersion` and `AWS::AppConfig::ExperimentRun`
    // providers word the ATTEMPT-counting shape, where that service's entry above carries the
    // bare envelope its APPLICATION provider words. Read from the recorded
    // `ResourceStatusReason` of a hosted version on a feature-flags profile whose flag document
    // states a non-boolean `enabled` (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-\
    // non-boolean-enabled-rejected`, whose reason reads `Resource handler returned message:
    // "<the service's sentence> (Service: AppConfig, Status Code: 400, Request ID: …) (SDK
    // Attempt Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`), and from the
    // recorded reason of an `AWS::AppConfig::ExperimentRun` whose update states the run's
    // description and its exposure together (check
    // `appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-\
    // in-one-update-rolled-back`, whose reason carries the same two segments). The other calls
    // each provider makes word the shape it words; a recording of one of them is what would
    // correct them.
    (
        "appconfig",
        "CreateHostedConfigurationVersion",
        SdkDiagnostic::Attempts,
    ),
    ("appconfig", "StartExperimentRun", SdkDiagnostic::Attempts),
    ("appconfig", "UpdateExperimentRun", SdkDiagnostic::Attempts),
    ("appconfig", "StopExperimentRun", SdkDiagnostic::Attempts),
    ("appconfig", "GetExperimentRun", SdkDiagnostic::Attempts),
    // The `AWS::AppFlow::Connector` provider — the custom connector an account REGISTERS
    // ([`crate::state::provisioner::appflow_connectors`]) — words the bare ENVELOPE, with no
    // attempt count after it, where that service's entry above carries the ATTEMPT-counting
    // shape its CONNECTOR PROFILE provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::AppFlow::Connector` whose provisioning Lambda declines
    // the registration in its configuration answer (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `appflow__cloudformation.deploy-appflow-custom-\
    // connector-lambda-reporting-failure-rejected`, whose reason reads `<the service's
    // sentence> (Service: Appflow, Status Code: 400, Request ID: …)` and closes there, where
    // the connector profile's recorded reason carries `(SDK Attempt Count: …)` past the closing
    // parenthesis). The rows are the calls that provider makes, each named by that service's
    // own model; a call of its that names none takes its service's own shape.
    ("appflow", "RegisterConnector", SdkDiagnostic::Envelope),
    (
        "appflow",
        "UpdateConnectorRegistration",
        SdkDiagnostic::Envelope,
    ),
    ("appflow", "UnregisterConnector", SdkDiagnostic::Envelope),
    ("appflow", "DescribeConnector", SdkDiagnostic::Envelope),
    // The `AWS::ApiGateway::RestApi` type's provider — the api ITSELF
    // ([`provisioning::apigateway_rest_api`]) — words the ATTEMPT-counting shape, where that
    // service's entry above carries the bare envelope its DEPLOYMENT provider words. Read from
    // the recorded `ResourceStatusReason` of an `AWS::ApiGateway::RestApi` whose declared
    // `ApiKeySourceType` is outside that service's value set (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `apigateway__cloudformation.deploy-cfn-apigateway-\
    // restapi-invalid-apikeysourcetype-rejected`, whose reason reads `Resource handler returned
    // message: "<the service's sentence> (Service: ApiGateway, Status Code: 400, Request ID: …)
    // (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: GeneralServiceException)`).
    // The two rows are the calls that provider makes whose operation this crate states; a call
    // of its that names none takes its service's own shape.
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "CreateRestApi",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "UpdateRestApi",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::ApiGateway::Method` type's provider — the method, the integration behind it and
    // the responses either side of it ([`provisioning::apigateway_rest_api::put_method`]) — words
    // the ATTEMPT-counting shape too, where that service's entry above carries the bare envelope
    // its DEPLOYMENT provider words. Read from the recorded `ResourceStatusReason` of an
    // `AWS::ApiGateway::Method` whose declared `RequestModels` names a model the api does not
    // hold (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `apigateway__cloudformation.cfn-method-request-model-reference-rejected`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: ApiGateway, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). The rows beside it are the same provider's other calls — the integration,
    // the two kinds of response and the patch a changed declaration is applied through — which
    // word the shape it words; a recording of one of them is what would correct them.
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "PutMethod",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "UpdateMethod",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "PutIntegration",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "PutIntegrationResponse",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "PutMethodResponse",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::ApiGateway::GatewayResponse` type's provider
    // ([`provisioning::apigateway_rest_api::gateway_response`]) words the ATTEMPT-counting shape
    // too, where that service's entry above carries the bare envelope its DEPLOYMENT provider
    // words. Read from the recorded `ResourceStatusReason` of an
    // `AWS::ApiGateway::GatewayResponse` whose declared `StatusCode` is outside the pattern that
    // member admits (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `apigateway__cloudformation.deploy-apigateway-gateway-response-invalid-status-code-\
    // rejected`, whose reason reads `Resource handler returned message: "<the service's
    // sentence> (Service: ApiGateway, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: GeneralServiceException)`). The put is the one call
    // that provider makes whose operation this crate states — it is both the create and the
    // change of a customization — and the read and the delete it makes name none, so those take
    // their service's own shape until a reason recorded for one corrects them.
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "PutGatewayResponse",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::ApiGateway::Authorizer` type's provider ([`provisioning::apigateway_rest_api::
    // access_control`]) words the ATTEMPT-counting shape too, where that service's entry above
    // carries the bare envelope its DEPLOYMENT provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::ApiGateway::Authorizer` declaring a `COGNITO_USER_POOLS`
    // authorizer whose `ProviderARNs` entry names no Amazon Cognito user pool (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check `apigateway__cloudformation__cognito-idp.\
    // deploy-apigateway-cognito-authorizer-invalid-provider-arn-rejected`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: ApiGateway, Status
    // Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: …)`).
    // That is the one reason RECORDED for this provider; the calls it makes on an authorizer it
    // already created word the shape it words, and a recording of one of them is what would
    // correct them.
    (
        crate::state::provisioner::API_GATEWAY_SIGNING_NAME,
        "CreateAuthorizer",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::ECS::CapacityProvider` type's provider
    // ([`crate::state::provisioner::ecs_capacity_providers`]) words the ATTEMPT-counting shape,
    // where that service's entry above carries the PROXIED one its TASK DEFINITION provider
    // words. Read from the recorded `ResourceStatusReason` of an `AWS::ECS::CapacityProvider`
    // whose declared `AutoScalingGroupProvider.AutoScalingGroupArn` names a group Amazon EC2
    // Auto Scaling does not hold (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__ecs.deploy-ecs-capacity-provider-with-nonexistent-asg-rejected`, whose
    // reason reads `Resource handler returned message: "Invalid request provided:
    // CreateCapacityProvider error: <the service's sentence> (Service: Ecs, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). The three rows are the calls that provider makes, which word the shape
    // it words; a recording of one of the other two is what would correct them.
    (
        crate::state::provisioner::ECS_SIGNING_NAME,
        "CreateCapacityProvider",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::ECS_SIGNING_NAME,
        "DeleteCapacityProvider",
        SdkDiagnostic::Attempts,
    ),
    (
        crate::state::provisioner::ECS_SIGNING_NAME,
        "DescribeCapacityProviders",
        SdkDiagnostic::Attempts,
    ),
    // AWS Elemental MediaConvert's three TRANSCODING types — the queue a stack's jobs run in,
    // the job template they are created from and the preset an output is written with
    // ([`provisioning::mediaconvert_resources`]) — are provisioned by a provider that words the
    // ATTEMPT-counting shape, where that service's entry above carries the semicolon-separated
    // one its certificate association's provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::MediaConvert::Queue` declared `RESERVED` — a type that
    // publishes no reservation-plan property, so the create reaches that service without the
    // settings a reserved queue requires (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `cloudformation__mediaconvert.deploy-mediaconvert-queue-reserved-pricing-plan-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: MediaConvert, Status Code: 400, Request ID: …) (SDK Attempt Count: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`). That is the one reason RECORDED for
    // these providers; the other eight rows are the same provider's other calls, which word the
    // shape it words — a recording of one of them is what would correct them.
    ("mediaconvert", "CreateQueue", SdkDiagnostic::Attempts),
    ("mediaconvert", "UpdateQueue", SdkDiagnostic::Attempts),
    ("mediaconvert", "DeleteQueue", SdkDiagnostic::Attempts),
    ("mediaconvert", "CreateJobTemplate", SdkDiagnostic::Attempts),
    ("mediaconvert", "UpdateJobTemplate", SdkDiagnostic::Attempts),
    ("mediaconvert", "DeleteJobTemplate", SdkDiagnostic::Attempts),
    ("mediaconvert", "CreatePreset", SdkDiagnostic::Attempts),
    ("mediaconvert", "UpdatePreset", SdkDiagnostic::Attempts),
    ("mediaconvert", "DeletePreset", SdkDiagnostic::Attempts),
    // The `AWS::XRay::ResourcePolicy` provider words the ATTEMPT-counting shape, where that
    // service's entry above carries the bare envelope its GROUP provider words. Read from the
    // recorded `ResourceStatusReason` of such a resource whose declared document that service
    // will not take (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__xray.deploy-xray-resource-policy-non-json-document-rejected`, whose
    // reason reads `Resource handler returned message: "Invalid request provided: <the sentence
    // an SDK states for a refusal the service worded none for> (Service: XRay, Status Code:
    // 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). The read and the delete beside it are the same provider's other calls
    // on the policy, which word the shape it words.
    (
        "xray",
        "PutResourcePolicy",
        SdkDiagnostic::Attempts,
    ),
    ("xray", "ListResourcePolicies", SdkDiagnostic::Attempts),
    ("xray", "DeleteResourcePolicy", SdkDiagnostic::Attempts),
    // The `AWS::CloudWatch::Alarm` type's provider holds a client of a later generation than the
    // rest of that service's providers: it words the comma-separated ATTEMPT-counting shape and
    // names the service by that model's own `sdkId` ([`SDK_PROVIDER_SERVICE_NAMES`]), where that
    // service's entry above carries the semicolon-separated PROXIED shape and the legacy client
    // name its COMPOSITE ALARM provider words. Read from the recorded `ResourceStatusReason` of
    // an `AWS::CloudWatch::Alarm` whose declared `Period` is outside the cadences that service
    // admits for an alarm evaluated over a wall-clock window (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__cloudwatch.deploy-cloudwatch-alarm-\
    // wall-clock-window-invalid-period-rejected-rollback`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: CloudWatch, Status Code: 400, Request
    // ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // GeneralServiceException)`). The put is the one call of that provider this crate can name
    // here — it is both the create and the in-place update of an alarm's configuration — because
    // the reads, the delete and the tag calls it makes are operations that service's OTHER
    // providers make too, and a row is keyed by the operation alone; those take their service's
    // own shape until a recording tells the providers apart.
    (
        crate::state::provisioner::CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_PUT_METRIC_ALARM,
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::CloudWatch::Dashboard` type's provider holds a client of a later generation than
    // that service's query-era surface as well, and of yet another one than the metric alarm's:
    // it words the BARE comma-separated envelope — the opening the attempt-counting shape shares
    // and nothing after it — and names the service by that model's own `sdkId`
    // ([`SDK_PROVIDER_SERVICE_NAMES`]), where that service's entry above carries the
    // semicolon-separated PROXIED shape and the legacy client name. Read from the recorded
    // `ResourceStatusReason` of an `AWS::CloudWatch::Dashboard` whose declared `DashboardBody`
    // sizes a widget wider than the dashboard grid (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__cloudwatch.deploy-dashboard-body-\
    // widget-wider-than-the-grid-rejected-and-rolled-back`, whose reason reads `Resource handler
    // returned message: "<the service's sentence> (Service: CloudWatch, Status Code: 400, Request
    // ID: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The put is the one call of
    // that provider this crate can name here — it is both the create and the in-place update of a
    // dashboard's body — because the read, the delete and the tag calls it makes are operations
    // that service's OTHER providers make too, and a row is keyed by the operation alone.
    (
        crate::state::provisioner::CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_PUT_DASHBOARD,
        SdkDiagnostic::Envelope,
    ),
    // The `AWS::BedrockAgentCore::ResourcePolicy` provider — the one that PUTS a policy
    // document on another AgentCore resource — reports the control plane through a client of
    // another generation than the rest of that estate's providers: it words the
    // semicolon-separated shape that NAMES the refused operation and the error code, and names
    // the service by that model's `sdkId` as written, where its service's entry above carries
    // the comma-separated attempt-counting shape and the closed-up name
    // ([`SDK_PROVIDER_SERVICE_NAMES`]). Read from the recorded `ResourceStatusReason` of such a
    // resource whose policy statement names a resource other than the one it is attached to
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `bedrock-agentcore-control__cloudformation.deploy-resource-policy-mismatched-arn-\
    // rejected-and-rolled-back`, whose reason reads `<the service's sentence> (Service: Bedrock
    // AgentCore Control; Operation: PutResourcePolicy; Status Code: 400; Error Code:
    // ValidationException; Request ID: …)`). The read and the delete beside it are the same
    // provider's other calls on the document, which word the shape it words.
    (
        "bedrock-agentcore",
        "PutResourcePolicy",
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock-agentcore",
        "GetResourcePolicy",
        SdkDiagnostic::Operation,
    ),
    (
        "bedrock-agentcore",
        "DeleteResourcePolicy",
        SdkDiagnostic::Operation,
    ),
    // The `AWS::BedrockAgentCore::Policy` provider — the one that creates a policy IN a policy
    // engine of that control plane — is written against a client of that same generation: it
    // words the semicolon-separated shape that NAMES the refused operation and the error code,
    // and names the service by that model's `sdkId` as written, where its service's entry above
    // carries the comma-separated attempt-counting shape and the closed-up name
    // ([`SDK_PROVIDER_SERVICE_NAMES`]). Read from the recorded `ResourceStatusReason` of such a
    // resource whose Cedar statement leaves the resource unconstrained (in the behavioral
    // corpus `simparity-behavioral-aws-v1`, check `bedrock-agentcore-control__cloudformation.\
    // deploy-policy-wildcard-resource-statement-rejected`, whose reason reads `<the service's
    // sentence> (Service: Bedrock AgentCore Control; Operation: CreatePolicy; Status Code: 400;
    // Error Code: ValidationException; Request ID: …)`). The read and the delete beside it are
    // the same provider's other calls on the policy, which word the shape it words.
    ("bedrock-agentcore", "CreatePolicy", SdkDiagnostic::Operation),
    ("bedrock-agentcore", "GetPolicy", SdkDiagnostic::Operation),
    ("bedrock-agentcore", "DeletePolicy", SdkDiagnostic::Operation),
    // The `AWS::BedrockAgentCore::Evaluator` provider is written against a client of that same
    // generation too: it words the semicolon-separated shape naming the refused operation and
    // the error code, and names the service by that model's `sdkId` as written. Read from the
    // recorded `ResourceStatusReason` of such a resource whose LLM-as-a-Judge instructions
    // write a placeholder that service defines no substitution for (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `bedrock-agentcore-control__cloudformation.\
    // deploy-evaluator-invalid-placeholder-rejected`, whose reason reads `<the service's
    // sentence> (Service: Bedrock AgentCore Control; Operation: CreateEvaluator; Status Code:
    // 400; Error Code: ValidationException; Request ID: …)` with `HandlerErrorCode:
    // InvalidRequest`). The read and the delete beside it are the same provider's other calls
    // on the evaluator, which word the shape it words.
    (
        "bedrock-agentcore",
        "CreateEvaluator",
        SdkDiagnostic::Operation,
    ),
    ("bedrock-agentcore", "GetEvaluator", SdkDiagnostic::Operation),
    (
        "bedrock-agentcore",
        "DeleteEvaluator",
        SdkDiagnostic::Operation,
    ),
    // The `AWS::BedrockAgentCore::Dataset` provider is written against a client of that same
    // generation as well: it words the semicolon-separated shape naming the refused operation
    // and the error code, and names the control plane by the EVALUATION surface its own client
    // carries rather than by that model's `sdkId` ([`SDK_PROVIDER_SERVICE_NAMES`]). Read from
    // the recorded `ResourceStatusReason` of such a resource one of whose inline examples omits
    // a field the declared schema type requires of one (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `bedrock-agentcore-control__cloudformation.deploy-\
    // dataset-missing-turns-field-rejected`, whose reason reads `<the service's sentence>
    // (Service: AgentCoreEvaluationControlPlane; Operation: CreateDataset; Status Code: 400;
    // Error Code: ValidationException; Request ID: …)` with `HandlerErrorCode: InvalidRequest`).
    // The read and the delete beside it are the same provider's other calls on the dataset,
    // which word the shape it words.
    ("bedrock-agentcore", "CreateDataset", SdkDiagnostic::Operation),
    ("bedrock-agentcore", "GetDataset", SdkDiagnostic::Operation),
    ("bedrock-agentcore", "DeleteDataset", SdkDiagnostic::Operation),
    // The AWS Client VPN types of Amazon EC2 — the endpoint and an ingress authorization rule
    // of one ([`crate::state::provisioner::client_vpn`]) — are provisioned by a provider that
    // words the ATTEMPT-counting shape, where that service's entry above carries the
    // semicolon-separated one its launch template's provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::EC2::ClientVpnEndpoint` whose declared client address
    // range is smaller than the published minimum (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check
    // `acm__cloudformation__ec2.deploy-ec2-client-vpn-endpoint-invalid-client-cidr-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence>
    // (Service: Ec2, Status Code: 400, Request ID: …)" …`). That is the one reason RECORDED
    // for these providers; the other rows are the same providers' other calls, which word the
    // shape they word — a recording of one of them is what would correct them.
    ("ec2", "CreateClientVpnEndpoint", SdkDiagnostic::Attempts),
    ("ec2", "DeleteClientVpnEndpoint", SdkDiagnostic::Attempts),
    (
        "ec2",
        "DescribeClientVpnEndpoints",
        SdkDiagnostic::Attempts,
    ),
    ("ec2", "AuthorizeClientVpnIngress", SdkDiagnostic::Attempts),
    ("ec2", "RevokeClientVpnIngress", SdkDiagnostic::Attempts),
    (
        "ec2",
        "DescribeClientVpnAuthorizationRules",
        SdkDiagnostic::Attempts,
    ),
    // The VPC FLOW LOG of Amazon EC2 ([`super::ec2_flow_log`]) is provisioned by a provider that
    // words the ATTEMPT-counting shape as well, where that service's entry above carries the
    // semicolon-separated one its launch template's provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::EC2::FlowLog` declared for a `cloud-watch-logs`
    // destination without the `DeliverLogsPermissionArn` such a destination's delivery requires
    // (in the behavioral corpus `simparity-behavioral-aws-v1`, check `cloudformation__ec2__iam__\
    // logs.deploy-ec2-flow-log-missing-deliver-logs-permission-arn-rejected-and-rolled-back`,
    // whose reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Ec2, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)`). The DELETE beside the create is the same provider's
    // other call on the flow log — no other type this emulator provisions makes either — while
    // the tag calls a flow log's tags become are NOT rows here, because every other provider of
    // that service makes the same calls and no reason of one is recorded.
    ("ec2", "CreateFlowLogs", SdkDiagnostic::Attempts),
    ("ec2", "DeleteFlowLogs", SdkDiagnostic::Attempts),
    // The SECURITY GROUP of Amazon EC2 ([`crate::state::provisioner::create_ec2_security_group`])
    // is provisioned by a provider that words the ATTEMPT-counting shape as well, where that
    // service's entry above carries the semicolon-separated one its launch template's provider
    // words. Read from the recorded `ResourceStatusReason` of an `AWS::EC2::SecurityGroup`
    // declared without the description `CreateSecurityGroup` requires — a presence that type's
    // schema structure leaves to that API — whose reason wraps that service's sentence naming
    // the service `Ec2` and the status `400` under `HandlerErrorCode: InvalidRequest` (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__ec2.cfn-ec2-securitygroup-schema-structure-defers-to-ec2-api-and-warns`).
    // The DELETE beside it is the same provider's other call on the group; the authorize and
    // revoke calls an inline rule of the group becomes are NOT rows here, because the standalone
    // `AWS::EC2::SecurityGroupIngress` and `AWS::EC2::SecurityGroupEgress` types are another
    // provider making the same calls and no reason of one is recorded — so each keeps its
    // service's own shape until one is.
    ("ec2", "CreateSecurityGroup", SdkDiagnostic::Attempts),
    ("ec2", "DeleteSecurityGroup", SdkDiagnostic::Attempts),
    // The SUBNET of a VPC ([`super::application_services::databases_and_networks::
    // create_ec2_subnet`]) is provisioned by a provider that words the BARE comma-separated
    // envelope — the service, the status and the call's own id, with no error code, no proxy and
    // no attempt count after it — where that service's entry above carries the
    // semicolon-separated one its launch template's provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::EC2::Subnet` whose declared `CidrBlock` lies outside
    // the block of the VPC it is created in (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__ec2.deploy-cfn-ec2-later-failure-\
    // rolls-back-eni-before-its-security-group`, whose reason reads `Resource handler returned
    // message: "<the service's sentence> (Service: Ec2, Status Code: 400, Request ID: …)"
    // (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The rows beside the create are the
    // same provider's other calls — the attribute switches it writes, the read its drift
    // detection makes and the delete — which word the shape it words; the tag calls a subnet's
    // tags become are NOT rows here, because every other provider of that service makes the
    // same calls and no reason of one is recorded.
    ("ec2", "CreateSubnet", SdkDiagnostic::Envelope),
    ("ec2", "ModifySubnetAttribute", SdkDiagnostic::Envelope),
    ("ec2", "DescribeSubnets", SdkDiagnostic::Envelope),
    ("ec2", "DeleteSubnet", SdkDiagnostic::Envelope),
    // The ENCLAVE CERTIFICATE IAM ROLE ASSOCIATION of Amazon EC2
    // ([`crate::state::provisioner::enclave_certificate_associations`]) is provisioned by a
    // provider that words the ATTEMPT-counting shape as well, where that service's entry above
    // carries the semicolon-separated one its launch template's provider words. Read from the
    // recorded `ResourceStatusReason` of an `AWS::EC2::EnclaveCertificateIamRoleAssociation`
    // whose `CertificateArn` names a certificate the certificate manager holds none under (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, check `acm__cloudformation__ec2__\
    // iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected`,
    // whose reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Ec2, Status Code: 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …,
    // HandlerErrorCode: InvalidRequest)` — with no error code and no proxy among the fields).
    // The rows beside the create are the same provider's other calls — the read its drift
    // detection makes and the delete that takes the association away — which word the shape it
    // words, and which no other type this emulator provisions makes.
    (
        "ec2",
        "AssociateEnclaveCertificateIamRole",
        SdkDiagnostic::Attempts,
    ),
    (
        "ec2",
        "GetAssociatedEnclaveCertificateIamRoles",
        SdkDiagnostic::Attempts,
    ),
    (
        "ec2",
        "DisassociateEnclaveCertificateIamRole",
        SdkDiagnostic::Attempts,
    ),
    // The CUSTOMER GATEWAY and the DHCP OPTIONS SET of Amazon EC2
    // ([`super::ec2_network_plumbing`]) are provisioned by providers that word the
    // ATTEMPT-counting shape as well, where that service's entry above carries the
    // semicolon-separated one its launch template's provider words. Read from the recorded
    // `ResourceStatusReason` of an `AWS::EC2::CustomerGateway` whose declared `BgpAsn` is no
    // autonomous-system number that service reads, and of an `AWS::EC2::DHCPOptions` whose
    // declared `NtpServers` carries text that is no address (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, checks
    // `cloudformation__ec2.deploy-ec2-customer-gateway-invalid-bgp-asn-rejected` and
    // `cloudformation__ec2.cfn-dhcp-options-invalid-ntp-server-rolls-back`, whose reasons read
    // `Resource handler returned message: "<the service's sentence> (Service: Ec2, Status Code:
    // 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: …)` — with
    // no error code and no proxy among the fields, and the fields separated by commas). The
    // DELETE beside each create is the same provider's other call on the resource, which no
    // other type this emulator provisions makes; the association calls the DHCP options set is
    // put on a VPC with belong to the `AWS::EC2::VPCDHCPOptionsAssociation` type's own provider
    // and are NOT rows here, and neither are the tag calls every other provider of that service
    // makes too.
    ("ec2", "CreateCustomerGateway", SdkDiagnostic::Attempts),
    ("ec2", "DeleteCustomerGateway", SdkDiagnostic::Attempts),
    ("ec2", "CreateDhcpOptions", SdkDiagnostic::Attempts),
    ("ec2", "DeleteDhcpOptions", SdkDiagnostic::Attempts),
    // ...and so is the EC2 INSTANCE CONNECT ENDPOINT's provider
    // ([`crate::state::provisioner::ec2_instance_connect_endpoints`]). Read from the recorded
    // `ResourceStatusReason` of an `AWS::EC2::InstanceConnectEndpoint` declared in a subnet that
    // service holds none under (in the same corpus, check `cloudformation__ec2.deploy-ec2-\
    // instance-connect-endpoint-invalid-subnet-rejected-and-rolled-back`, whose reason reads
    // `Resource handler returned message: "<the service's sentence> (Service: Ec2, Status Code:
    // 400, Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // NotFound)`). The read its drift detection makes and the delete beside the create are the
    // same provider's other calls on the endpoint, which no other type this emulator provisions
    // makes.
    (
        "ec2",
        "CreateInstanceConnectEndpoint",
        SdkDiagnostic::Attempts,
    ),
    (
        "ec2",
        "DeleteInstanceConnectEndpoint",
        SdkDiagnostic::Attempts,
    ),
    (
        "ec2",
        "DescribeInstanceConnectEndpoints",
        SdkDiagnostic::Attempts,
    ),
    // The MOUNT TARGET of an Amazon EFS file system ([`provisioning::efs_resources`]) is
    // provisioned by a provider that words NO diagnostic around a refusal of any class but a
    // refused REQUEST, where that service's entry above carries the attempt-counting shape its
    // file system's provider words. Read from the recorded `ResourceStatusReason` of an
    // `AWS::EFS::MountTarget` declared in a subnet whose Availability Zone the file system
    // already has a mount target in (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__efs.deploy-cfn-efs-mount-target-second-in-same-az-rejected`, whose
    // reason reads `Resource handler returned message: "mount target already exists in this AZ"
    // (RequestToken: …, HandlerErrorCode: AlreadyExists)` — that service's own sentence with no
    // SDK diagnostic after it at all). The calls the same provider makes on a mount target it
    // already created word the shape it words; a recording of one of them is what would correct
    // them.
    (
        super::efs_resources::EFS_SIGNING_NAME,
        "CreateMountTarget",
        SdkDiagnostic::EnvelopeOnRefusedRequest,
    ),
    (
        super::efs_resources::EFS_SIGNING_NAME,
        "DeleteMountTarget",
        SdkDiagnostic::EnvelopeOnRefusedRequest,
    ),
    (
        super::efs_resources::EFS_SIGNING_NAME,
        "DescribeMountTargets",
        SdkDiagnostic::EnvelopeOnRefusedRequest,
    ),
    (
        super::efs_resources::EFS_SIGNING_NAME,
        "ModifyMountTargetSecurityGroups",
        SdkDiagnostic::EnvelopeOnRefusedRequest,
    ),
    // The `AWS::ElasticLoadBalancingV2::LoadBalancer` type's provider words the ATTEMPT-counting
    // shape, where that service's entry above carries the bare envelope its LISTENER RULE
    // provider words. Read from the recorded `ResourceStatusReason` of a load balancer whose
    // declared `Scheme` is outside the set that member admits (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__cloudfront__ec2__elbv2.deploy-\
    // loadbalancer-invalid-scheme-rejected`, whose reason reads `Resource handler returned
    // message: "<the service's sentence> (Service: ElasticLoadBalancingV2, Status Code: 400,
    // Request ID: …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`). The rows beside the create are the same provider's other calls — the
    // attributes it applies, the three placement calls an update makes and the delete — which
    // word the shape it words; a recording of one of them is what would correct them.
    (
        "elasticloadbalancing",
        "CreateLoadBalancer",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "ModifyLoadBalancerAttributes",
        SdkDiagnostic::Attempts,
    ),
    ("elasticloadbalancing", "SetSubnets", SdkDiagnostic::Attempts),
    (
        "elasticloadbalancing",
        "SetSecurityGroups",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "SetIpAddressType",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "DeleteLoadBalancer",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::ElasticLoadBalancingV2::TargetGroup` type's provider words the ATTEMPT-counting
    // shape too, where that service's entry above carries the bare envelope its LISTENER RULE
    // provider words. Read from the recorded `ResourceStatusReason` of a target group declared on
    // a port its protocol does not support (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__elbv2.cfn-elbv2-geneve-target-group-\
    // wrong-port-rejected`, whose reason reads `Resource handler returned message: "<the
    // service's sentence> (Service: ElasticLoadBalancingV2, Status Code: 400, Request ID: …) (SDK
    // Attempt Count: …)" (RequestToken: …, HandlerErrorCode: InvalidRequest)`). The rows beside
    // the create are the same provider's other calls — the attributes it applies, the targets it
    // registers, the modification an update makes and the delete — which word the shape it words;
    // a recording of one of them is what would correct them.
    (
        "elasticloadbalancing",
        "CreateTargetGroup",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "ModifyTargetGroup",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "ModifyTargetGroupAttributes",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "RegisterTargets",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "DeleteTargetGroup",
        SdkDiagnostic::Attempts,
    ),
    // The `AWS::ElasticLoadBalancingV2::TrustStoreRevocation` type's provider words the
    // ATTEMPT-counting shape too, where that service's entry above carries the bare envelope its
    // LISTENER RULE provider words. Read from the recorded `ResourceStatusReason` of a revocation
    // file pointed at an Amazon S3 object nothing staged (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `cloudformation__elbv2__s3.cfn-truststorerevocation-\
    // missing-s3-object-rejected`, whose reason reads `<the service's sentence> (Service:
    // ElasticLoadBalancingV2, Status Code: 400, Request ID: …) (SDK Attempt Count: …)`). The
    // removal beside the add is the same provider's other call, which words the shape it words; a
    // recording of it is what would correct it.
    (
        "elasticloadbalancing",
        "AddTrustStoreRevocations",
        SdkDiagnostic::Attempts,
    ),
    (
        "elasticloadbalancing",
        "RemoveTrustStoreRevocations",
        SdkDiagnostic::Attempts,
    ),
    // The calls that act on a listener's CERTIFICATE LIST are CloudFormation's own, not a
    // registry provider's: an `AWS::ElasticLoadBalancingV2::ListenerCertificate` is deployed by
    // a handler CloudFormation ships ([`provisioning::elbv2_listener_certificate`]), built
    // against a generation of that service's SDK that words the PROXIED shape — where the
    // providers of the types that ARE resources of that service word the two comma-separated
    // shapes above: the load balancer's and the target group's count their SDK's attempts, and
    // the other two word its entry's bare envelope.
    // Read from the recorded `ResourceStatusReason` of a `ListenerCertificate` pointed at a
    // well-formed certificate ARN that service resolves to nothing (in the behavioral corpus
    // `simparity-behavioral-aws-v1`, check `acm__cloudformation__ec2__elbv2.cfn-\
    // listenercertificate-nonexistent-certificate-rejected`, whose reason reads `<the service's
    // sentence> (Service: AmazonElasticLoadBalancing; Status Code: 400; Error Code:
    // CertificateNotFound; Request ID: …; Proxy: null)`, with no provider envelope quoted around
    // it at all).
    (
        "elasticloadbalancing",
        "AddListenerCertificates",
        SdkDiagnostic::Proxied,
    ),
    (
        "elasticloadbalancing",
        "RemoveListenerCertificates",
        SdkDiagnostic::Proxied,
    ),
    (
        "elasticloadbalancing",
        "DescribeListenerCertificates",
        SdkDiagnostic::Proxied,
    ),
    // The `AWS::Route53::TrafficPolicy` type's provider ([`provisioner::route53_policies`]) words
    // the semicolon-separated shape that NAMES the call and the error code it was refused with,
    // where that service's entry above carries the ATTEMPT-counting one its RECORD SET provider
    // words. Read from the recorded `ResourceStatusReason` of an `AWS::Route53::TrafficPolicy`
    // whose declared `Document` names a start reference the document does not declare (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__route53.deploy-route53-trafficpolicy-invalid-document-rejected`, whose
    // reason reads `Resource handler returned message: "<the service's sentence> (Service:
    // Route 53; Operation: CreateTrafficPolicy; Status Code: 400; Error Code:
    // InvalidTrafficPolicyDocument; Request ID: …)" (RequestToken: …, HandlerErrorCode:
    // InvalidRequest)`, with no attempt count past the closing parenthesis). The rows beside the
    // create are the same provider's other calls — the read its drift detection makes and the
    // delete that removes the policy — which word the shape it words.
    ("route53", "CreateTrafficPolicy", SdkDiagnostic::Operation),
    ("route53", "GetTrafficPolicy", SdkDiagnostic::Operation),
    ("route53", "DeleteTrafficPolicy", SdkDiagnostic::Operation),
    // The `AWS::SecretsManager::RotationSchedule` type's provider
    // ([`provisioning::secretsmanager_rotation_schedule`]) words the ATTEMPT-counting shape,
    // where that service's entry above carries the bare envelope its RESOURCE-POLICY provider
    // words. Read from the recorded `ResourceStatusReason` of an
    // `AWS::SecretsManager::RotationSchedule` whose rotation function's own policy does not let
    // that service invoke it (in the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__iam__lambda__secretsmanager.deploy-secretsmanager-rotationschedule-\
    // missing-invoke-permission-rejected`, whose reason reads `Resource handler returned
    // message: "<the service's sentence> (Service: SecretsManager, Status Code: 400, Request ID:
    // …) (SDK Attempt Count: …)" (RequestToken: …, HandlerErrorCode: AccessDenied)`), and
    // confirmed by a second reason of the same provider over another refusal of the same call —
    // a declaration whose `RotationRules` state a rotation frequency and a schedule expression
    // together (check `cloudformation__secretsmanager.deploy-secretsmanager-rotationschedule-\
    // conflicting-rules-rejected-and-rolled-back`, whose reason carries the same count under
    // `HandlerErrorCode: InvalidRequest`), so the shape belongs to the provider rather than to
    // the class its refusal fell in. The cancel
    // beside the rotation is the same provider's other call — the one its removal makes, which no
    // other provider of this service makes — and it words the shape that provider words; a
    // recording of it is what would correct it. The stabilisation and drift READ this provider
    // makes (`DescribeSecret`) is NOT here, although the same provider makes it: the SECRET's own
    // provider calls that operation too, and a row is keyed by the operation alone, so a row for
    // it would word this provider's shape for that one as well — it stays at its service's own
    // shape until the two providers can be told apart. The RESOURCE POLICY's provider is not here:
    // the only recorded reason of it carries the bare envelope, which is the reason that service's
    // own entry was read from.
    (
        SECRETSMANAGER_SIGNING_NAME,
        "RotateSecret",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "CancelRotateSecret",
        SdkDiagnostic::Attempts,
    ),
    // The SECRET's own provider ([`provisioning::secretsmanager_secret`]) words the
    // ATTEMPT-counting shape as well, where that service's entry above carries the bare envelope
    // its resource-policy provider words. Read from the recorded `ResourceStatusReason` of a
    // stack whose replacement `CreateSecret` asked for a name an active secret already held (in
    // the behavioral corpus `simparity-behavioral-aws-v1`, check
    // `cloudformation__secretsmanager.cfn-secretsmanager-secret-name-collision-on-replacement-\
    // rejected-and-rolled-back`, whose reason reads `Resource handler returned message: "<the
    // service's sentence> (Service: SecretsManager, Status Code: 400, Request ID: …) (SDK Attempt
    // Count: …)" (RequestToken: …, HandlerErrorCode: AlreadyExists)`). The rows beside the create
    // are the same provider's other calls — the in-place update, the delete, the de-replication
    // that delete makes first, the password generation a declaration asking for a generated value
    // needs, and the two tag writes an in-place update reconciles the tag set through — which
    // word the shape that provider words; a recording of one of them is what would correct them.
    // Its `DescribeSecret` is not among them, for the reason the rotation schedule's rows record.
    (
        SECRETSMANAGER_SIGNING_NAME,
        "CreateSecret",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "UpdateSecret",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "DeleteSecret",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "RemoveRegionsFromReplication",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "GetRandomPassword",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "TagResource",
        SdkDiagnostic::Attempts,
    ),
    (
        SECRETSMANAGER_SIGNING_NAME,
        "UntagResource",
        SdkDiagnostic::Attempts,
    ),
    // Amazon RDS has NO row here: its DB instance's and its two parameter-group types'
    // providers were recorded wording the ATTEMPT-counting shape while that service's entry
    // carried the bare envelope, and the DB subnet group's provider — the one that envelope was
    // read from — is now recorded wording the same count, so every recorded provider of that
    // service words one shape and it belongs to the service's own entry
    // ([`SDK_SERVICE_NAMES`]), which cites all four reasons.
    // The `AWS::Backup::LegalHold` provider words the OPERATION-naming shape, where AWS
    // Backup's own entry above carries the ATTEMPT-counting one its BACKUP PLAN provider
    // words. Read from the recorded `ResourceStatusReason` of an `AWS::Backup::LegalHold`
    // whose `RecoveryPointSelection` carries a `DateRange` reaching into the future (in the
    // behavioral corpus `simparity-behavioral-aws-v1`, check
    // `backup__cloudformation.deploy-backup-legal-hold-future-to-date-rejected`, whose reason
    // reads `<the service's sentence> Response body: {…} (Service: Backup; Operation:
    // CreateLegalHold; Status Code: 400; Error Code: InvalidParameterValueException; Request
    // ID: …)` with `HandlerErrorCode: InvalidRequest`). That provider also states the refused
    // answer's own body before the diagnostic ([`SDK_RESPONSE_BODY_CALLS`]). The rows beside
    // the create are the other calls that provider makes whose operation this crate states,
    // which word the shape it words; a recording of one of them is what would correct them.
    ("backup", "CreateLegalHold", SdkDiagnostic::Operation),
    ("backup", "GetLegalHold", SdkDiagnostic::Operation),
    ("backup", "CancelLegalHold", SdkDiagnostic::Operation),
];

/// The SDK NAME a provider reports the service it called under, where that differs from the name
/// its service's own entry carries ([`SDK_SERVICE_NAMES`]), keyed by the OPERATION the refused
/// call named exactly as [`SDK_PROVIDER_SHAPES`] is.
///
/// The name in the diagnostic is the name of the SDK CLIENT the caller used, so it travels with
/// the same thing the shape does: a handler built against another generation of a service's SDK
/// names that generation's client, where a registry provider of the same service names the one
/// it was generated with.
const SDK_PROVIDER_SERVICE_NAMES: &[(&str, &str, &str)] = &[
    // The AgentCore RESOURCE-POLICY provider's client names the control plane by that model's
    // `sdkId` as written, spaces and all — read from the same recorded reason the rows for its
    // three calls in [`SDK_PROVIDER_SHAPES`] cite, where the rest of that estate's providers
    // name it with the spaces closed up.
    (
        "bedrock-agentcore",
        "PutResourcePolicy",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    (
        "bedrock-agentcore",
        "GetResourcePolicy",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    (
        "bedrock-agentcore",
        "DeleteResourcePolicy",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    // The POLICY provider's client names the control plane by that model's `sdkId` as written
    // too — read from the same recorded reason the rows for its three calls in
    // [`SDK_PROVIDER_SHAPES`] cite.
    ("bedrock-agentcore", "CreatePolicy", AGENTCORE_CONTROL_SDK_ID),
    ("bedrock-agentcore", "GetPolicy", AGENTCORE_CONTROL_SDK_ID),
    (
        "bedrock-agentcore",
        "DeletePolicy",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    // The EVALUATOR provider's client names the control plane by that model's `sdkId` as
    // written as well — read from the same recorded reason the rows for its three calls in
    // [`SDK_PROVIDER_SHAPES`] cite.
    (
        "bedrock-agentcore",
        "CreateEvaluator",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    (
        "bedrock-agentcore",
        "GetEvaluator",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    (
        "bedrock-agentcore",
        "DeleteEvaluator",
        AGENTCORE_CONTROL_SDK_ID,
    ),
    // The DATASET provider's client names that control plane by its EVALUATION surface instead
    // — the one an evaluation dataset belongs to — where the providers above name it by that
    // model's `sdkId`. Read from the same recorded reason the rows for its three calls in
    // [`SDK_PROVIDER_SHAPES`] cite.
    (
        "bedrock-agentcore",
        "CreateDataset",
        AGENTCORE_EVALUATION_CONTROL_PLANE_NAME,
    ),
    (
        "bedrock-agentcore",
        "GetDataset",
        AGENTCORE_EVALUATION_CONTROL_PLANE_NAME,
    ),
    (
        "bedrock-agentcore",
        "DeleteDataset",
        AGENTCORE_EVALUATION_CONTROL_PLANE_NAME,
    ),
    // The certificate-list calls name the client of the generation that words the proxied shape
    // beside them, whose client for Elastic Load Balancing v2 is `AmazonElasticLoadBalancing` —
    // read from the same recorded reason those rows cite.
    (
        "elasticloadbalancing",
        "AddListenerCertificates",
        LEGACY_ELB_SDK_NAME,
    ),
    (
        "elasticloadbalancing",
        "RemoveListenerCertificates",
        LEGACY_ELB_SDK_NAME,
    ),
    (
        "elasticloadbalancing",
        "DescribeListenerCertificates",
        LEGACY_ELB_SDK_NAME,
    ),
    // The `AWS::Route53::TrafficPolicy` type's provider reports Amazon Route 53 as `Route 53` —
    // that model's own `sdkId` verbatim, with the space — where that service's entry names it
    // `Route53` for the RECORD SET provider its own reason was read from. Read from the same
    // recorded reason its rows of [`SDK_PROVIDER_SHAPES`] cite, and keyed by the same calls.
    ("route53", "CreateTrafficPolicy", ROUTE53_SDK_ID_NAME),
    ("route53", "GetTrafficPolicy", ROUTE53_SDK_ID_NAME),
    ("route53", "DeleteTrafficPolicy", ROUTE53_SDK_ID_NAME),
    // The `AWS::ECS::CapacityProvider` type's provider reports Amazon ECS as `Ecs` — that
    // model's own `sdkId` (`ECS`) with only the initial capitalised, the name the generation of
    // SDK client it holds carries — where that service's entry names it `AmazonECS` for the TASK
    // DEFINITION provider its own reason was read from. Read from the same recorded reason its
    // rows of [`SDK_PROVIDER_SHAPES`] cite, and keyed by the same calls.
    (
        crate::state::provisioner::ECS_SIGNING_NAME,
        "CreateCapacityProvider",
        ECS_SDK_ID_NAME,
    ),
    (
        crate::state::provisioner::ECS_SIGNING_NAME,
        "DeleteCapacityProvider",
        ECS_SDK_ID_NAME,
    ),
    (
        crate::state::provisioner::ECS_SIGNING_NAME,
        "DescribeCapacityProviders",
        ECS_SDK_ID_NAME,
    ),
    // The `AWS::CloudWatch::Alarm` type's provider reports Amazon CloudWatch by that model's own
    // `sdkId` (`CloudWatch`, `smithy_query(query="service_info")` on that service's model) —
    // where that service's entry names it by the client of its query-era surface for the
    // COMPOSITE ALARM provider its own reason was read from. Read from the same recorded reason
    // its row of [`SDK_PROVIDER_SHAPES`] cites, and keyed by the same call.
    (
        crate::state::provisioner::CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_PUT_METRIC_ALARM,
        CLOUDWATCH_SDK_ID_NAME,
    ),
    // The `AWS::CloudWatch::Dashboard` type's provider reports that service by the same `sdkId`,
    // which the generation of client it holds carries too — read from the same recorded reason
    // its row of [`SDK_PROVIDER_SHAPES`] cites, and keyed by the same call.
    (
        crate::state::provisioner::CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_PUT_DASHBOARD,
        CLOUDWATCH_SDK_ID_NAME,
    ),
];

/// The one call of the metric-alarm provider this crate can key a row on, as Amazon CloudWatch's
/// own model names it ([`SDK_PROVIDER_SHAPES`]).
const CLOUDWATCH_PUT_METRIC_ALARM: &str =
    crate::state::provisioner::cloudwatch_alarms::PUT_METRIC_ALARM;

/// The one call of the DASHBOARD provider this crate can key a row on, as that same model names
/// it ([`SDK_PROVIDER_SHAPES`]).
const CLOUDWATCH_PUT_DASHBOARD: &str = crate::state::provisioner::PUT_DASHBOARD;

/// See [`SDK_PROVIDER_SERVICE_NAMES`]: Amazon CloudWatch's own `sdkId`, which is the name the
/// generation of SDK client the metric-alarm provider holds reports that service under.
const CLOUDWATCH_SDK_ID_NAME: &str = "CloudWatch";

/// See [`SDK_PROVIDER_SERVICE_NAMES`]: Amazon ECS's `sdkId` as the capacity provider's own SDK
/// client spells it.
const ECS_SDK_ID_NAME: &str = "Ecs";

/// See [`SDK_PROVIDER_SERVICE_NAMES`]: Amazon Route 53's `sdkId` as the traffic policy
/// provider's own SDK client spells it.
const ROUTE53_SDK_ID_NAME: &str = "Route 53";

/// See [`SDK_PROVIDER_SERVICE_NAMES`].
const LEGACY_ELB_SDK_NAME: &str = "AmazonElasticLoadBalancing";

/// See [`SDK_PROVIDER_SERVICE_NAMES`]: the Amazon Bedrock AgentCore control plane's `sdkId`
/// as that model writes it (`smithy_query(query="service_info")` on that service's model).
const AGENTCORE_CONTROL_SDK_ID: &str = "Bedrock AgentCore Control";

/// See [`SDK_PROVIDER_SERVICE_NAMES`]: the name the DATASET provider's own SDK client reports
/// that control plane under — its evaluation surface, which is the one an evaluation dataset
/// and its examples belong to.
const AGENTCORE_EVALUATION_CONTROL_PLANE_NAME: &str = "AgentCoreEvaluationControlPlane";

/// The SDK name the provider that called `operation` of `signing_name` reports that service
/// under, where that differs from its service's own ([`SDK_PROVIDER_SERVICE_NAMES`]).
fn provider_service_name(signing_name: &str, operation: Option<&str>) -> Option<&'static str> {
    let operation = operation?;
    SDK_PROVIDER_SERVICE_NAMES
        .iter()
        .find(|(name, called, _)| *name == signing_name && *called == operation)
        .map(|(_, _, service)| *service)
}

/// The shape the provider that called `operation` of `signing_name` words, where that differs
/// from its service's own ([`SDK_PROVIDER_SHAPES`]).
fn provider_shape(signing_name: &str, operation: Option<&str>) -> Option<SdkDiagnostic> {
    let operation = operation?;
    SDK_PROVIDER_SHAPES
        .iter()
        .find(|(name, called, _)| *name == signing_name && *called == operation)
        .map(|(_, _, shape)| *shape)
}

/// The SHAPE of the parenthesis an SDK appends to the message of the exception it raises for
/// a refused call.
///
/// Each names the service and the HTTP status; what differs is what else they carry and how
/// the parts are separated. Which of them a called service's SDK words is that SDK's, and it
/// is not derivable from the service, so it is RECORDED per service in
/// [`SDK_SERVICE_NAMES`] — each entry citing where that shape was read from, with
/// [`SDK_PROVIDER_SHAPES`] recording the providers of a service that word another one — and a
/// service with no entry has no diagnostic invented for it at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SdkDiagnostic {
    /// `(Service: <service>, Status Code: <status>, Request ID: <id>) (SDK Attempt Count:
    /// <n>)` — comma-separated, with the call's id (or ids) and how many attempts the SDK
    /// made at it.
    Attempts,
    /// `(Service: <service>; Operation: <operation>; Status Code: <status>; Error Code:
    /// <code>; Request ID: <id>)` — semicolon-separated, naming the operation that was
    /// refused and the error code it was refused with in place of the attempt count.
    Operation,
    /// `(Service: <service>, Status Code: <status>, Request ID: <id>)` — the same
    /// comma-separated envelope [`SdkDiagnostic::Attempts`] opens with, and NOTHING after it:
    /// the SDK of such a service words no attempt count at all.
    Envelope,
    /// [`SdkDiagnostic::Envelope`] for a refusal of the REQUEST, and NOTHING AT ALL for one of
    /// any other class ([`handler_error_code`]): the providers of such a service's types pass
    /// the SDK's own exception on for the invalid-request class — where the diagnostic is part
    /// of the message that exception carries — and report every other class as the owning
    /// service's own sentence alone.
    EnvelopeOnRefusedRequest,
    /// `(Service: <service>; Status Code: <status>; Error Code: <code>; Request ID: <id>;
    /// Proxy: null)` — semicolon-separated like [`SdkDiagnostic::Operation`], naming the error
    /// code the call was refused with but not the call, and closing with the PROXY the SDK made
    /// the request through: `null` for the direct call this emulator's in-process dispatch is.
    Proxied,
}

/// The services whose answers carry an EXTENDED request id beside the request id, which
/// their SDK states in the diagnostic too.
///
/// Amazon S3 is one: every S3 response carries `x-amz-id-2` beside `x-amz-request-id`, and the
/// exception an S3 SDK raises states both ("Request ID: ..., Extended Request ID: ...").
/// Amazon Kinesis Data Streams and Amazon Data Firehose are two more, as the recorded reasons
/// cited in their entries of [`SDK_SERVICE_NAMES`] carry. A service with no entry answers one
/// id, and its diagnostic states that one.
pub(super) const SDK_EXTENDED_REQUEST_ID_SERVICES: &[&str] = &[
    "s3",
    crate::state::provisioner::KINESIS_SIGNING_NAME,
    crate::state::provisioner::FIREHOSE_SIGNING_NAME,
];

/// Those of them whose REQUEST id is a short opaque token in upper case rather than a uuid.
///
/// Amazon S3's `x-amz-request-id` is such a token, where the request id of every other service
/// here — Kinesis and Firehose among them — is a uuid ([`crate::state::new_request_id`]). Which
/// of the two a service answers is that service's, so it is recorded rather than derived from
/// whether it answers an extended id at all.
pub(super) const SDK_SHORT_REQUEST_ID_SERVICES: &[&str] = &["s3"];

/// How many characters such a short request id carries.
pub(super) const SDK_SHORT_REQUEST_ID_CHARACTERS: usize = 16;

/// How many characters the EXTENDED request id carries: a long opaque token, which is what
/// `x-amz-id-2` is.
pub(super) const SDK_EXTENDED_REQUEST_ID_CHARACTERS: usize = 64;

/// The request id — and the extended request id where the service answers one — that the
/// diagnostic states for a call to `signing_name`.
///
/// Both are this call's own, minted per call as every identifier this service hands out is:
/// the in-process answer carries none of its own, and they identify the CALL rather than
/// anything about the resource.
pub(super) fn sdk_request_ids(signing_name: &str) -> String {
    if !SDK_EXTENDED_REQUEST_ID_SERVICES.contains(&signing_name) {
        return format!("Request ID: {}", crate::state::new_request_id());
    }
    let request_id = if SDK_SHORT_REQUEST_ID_SERVICES.contains(&signing_name) {
        crate::state::new_identifier_digits("sdk-request", SDK_SHORT_REQUEST_ID_CHARACTERS)
            .to_uppercase()
    } else {
        crate::state::new_request_id()
    };
    format!(
        "Request ID: {request_id}, Extended Request ID: {}",
        crate::state::new_identifier_digits(
            "sdk-extended-request",
            SDK_EXTENDED_REQUEST_ID_CHARACTERS
        ),
    )
}

/// The diagnostic an AWS SDK appends to the message of the exception it raises for a refused
/// call: which service refused it, the HTTP status it answered with, the id (or ids) of the
/// call and how many attempts the SDK made at it.
///
/// `None` for a service [`SDK_SERVICE_NAMES`] does not name, which leaves the message as
/// that service worded it — for a diagnostic that NAMES the operation when the caller
/// named none, since an operation is not something to invent, and for a service whose
/// providers report one only on a refusal of the REQUEST
/// ([`SdkDiagnostic::EnvelopeOnRefusedRequest`]) when the refusal falls in another class.
///
/// `operation` is the called operation as its own model names it, which only a caller that
/// knows which operation it is making can state ([`call_rest_json_named`]); `uri` is the path
/// the call was made on, which is what says which of the services sharing one signing name
/// served it ([`SDK_SHARED_NAME_PREFIXES`]).
pub(super) fn sdk_diagnostic(
    signing_name: &str,
    operation: Option<&str>,
    uri: Option<&str>,
    status: u16,
    code: &str,
) -> Option<String> {
    sdk_diagnostic_as(None, signing_name, operation, uri, status, code)
}

/// [`sdk_diagnostic`] for a provider that STATES the SDK name its own client reports the
/// called service under, which nothing about the call itself says.
///
/// The tables above tell the claimants of a shared signing name apart by the call — its
/// operation ([`SDK_SHARED_NAME_SERVICES`]) or its URI ([`SDK_SHARED_NAME_PREFIXES`]) — and
/// that answers only where those differ. Three control planes of one relational front door
/// are not such a set: they share the signing name, the API version, the one path an
/// awsQuery request is bound to AND the action names, so nothing on the wire says which of
/// them a provider called. What does is the provider itself: a resource provider is a
/// per-TYPE artifact built against ONE service's SDK client, and that client's name is what
/// the exception it raises states — so the arm that makes the call passes it
/// ([`in_process_calls::call_query_as`]).
///
/// `sdk_service` is that name; `None` is [`sdk_diagnostic`], which reads the name off the
/// tables. Only the NAME is stated: the shape, the ids and the attempt count are the called
/// service's own and are computed exactly as they are for every other call.
pub(super) fn sdk_diagnostic_as(
    sdk_service: Option<&str>,
    signing_name: &str,
    operation: Option<&str>,
    uri: Option<&str>,
    status: u16,
    code: &str,
) -> Option<String> {
    // The SURFACE of a shared signing name the call was made on, which names its own service
    // whatever the name resolves to otherwise.
    let surface = shared_name_service_at(signing_name, uri);
    let (service, shape) = surface
        .or_else(|| {
            SDK_SERVICE_NAMES
                .iter()
                .find(|(name, _, _)| *name == signing_name)
                .map(|(_, service, shape)| (*service, *shape))
        })
        // A signing name several services share is identified by the OPERATION that was
        // called, not by the name ([`SDK_SHARED_NAME_SERVICES`]).
        .or_else(|| shared_name_service(signing_name, operation))?;

    // The shape the PROVIDER that made this call words, where that service's providers do not
    // all word the same one ([`SDK_PROVIDER_SHAPES`]). Keyed by the operation's name, which
    // the claimants of a shared signing name can share — so it is not asked for a call a URI
    // prefix already resolved to one surface, whose own row states what that surface's
    // provider words.
    let shape = match surface {
        Some(_) => shape,
        None => provider_shape(signing_name, operation).unwrap_or(shape),
    };
    // And the name that provider's own SDK client reports the service under, where that differs
    // from its service's ([`SDK_PROVIDER_SERVICE_NAMES`]) — keyed the same way, and so not asked
    // for a call a URI prefix already resolved to one surface, for the same reason.
    let service = match surface {
        Some(_) => service,
        None => provider_service_name(signing_name, operation).unwrap_or(service),
    };
    // ...and, for a call on one SURFACE of a shared signing name, the name and shape the
    // PROVIDER that made it words, where that surface's providers do not all word its own
    // ([`SDK_SURFACE_PROVIDERS`]). Keyed by an operation only that surface publishes, so it
    // cannot answer for a sharing service's provider.
    let (service, shape) =
        surface_provider(signing_name, uri, operation).unwrap_or((service, shape));
    // And the name the CALLER stated, where it stated one: the provider knows which SDK
    // client it holds where nothing on the wire does.
    let service = sdk_service.unwrap_or(service);
    // The envelope the two comma-separated shapes open with, written once so the two cannot
    // state the service, the status and the call's id differently.
    let envelope = || {
        format!(
            "(Service: {service}, Status Code: {status}, {})",
            sdk_request_ids(signing_name),
        )
    };
    match shape {
        SdkDiagnostic::Attempts => Some(format!(
            "{} (SDK Attempt Count: {})",
            envelope(),
            sdk_attempt_count(code),
        )),
        SdkDiagnostic::Operation => operation.map(|operation| {
            format!(
                "(Service: {service}; Operation: {operation}; Status Code: {status}; \
                 Error Code: {code}; {})",
                sdk_request_ids(signing_name),
            )
        }),
        SdkDiagnostic::Envelope => Some(envelope()),
        SdkDiagnostic::EnvelopeOnRefusedRequest => {
            (handler_error_code(code) == HANDLER_ERROR_INVALID_REQUEST).then(envelope)
        }
        SdkDiagnostic::Proxied => Some(format!(
            "(Service: {service}; Status Code: {status}; Error Code: {code}; {}; \
             Proxy: {SDK_DIRECT_CALL_PROXY})",
            sdk_request_ids(signing_name),
        )),
    }
}

/// The PROXY an SDK that words one states for a call it made DIRECTLY, with no proxy
/// configured — which is every call this emulator's in-process dispatch makes
/// ([`in_process_calls::dispatch`]).
pub(super) const SDK_DIRECT_CALL_PROXY: &str = "null";

/// How many attempts an AWS SDK makes at a call whose refusal it classifies as worth
/// retrying: its default maximum, reached because every attempt was refused the same way.
pub(super) const SDK_RETRIED_ATTEMPTS: u32 = 3;

/// How many it makes at a refusal it does not retry: the one call it was asked for.
pub(super) const SDK_SINGLE_ATTEMPT: u32 = 1;

/// The classes of refusal an SDK retries, as [`HANDLER_ERROR_CLASSES`] names them: a
/// throttled call, an exhausted service limit and a service that failed are conditions that
/// can clear on their own, where a refusal of the REQUEST cannot and is raised on the first
/// attempt.
pub(super) const SDK_RETRIED_CLASSES: [&str; 3] =
    ["Throttling", "ServiceLimitExceeded", "GeneralServiceException"];

/// The attempt count the diagnostic reports for a refusal carrying `code`, from the class
/// that code falls in ([`handler_error_code`]) — never from the message, which a request can
/// influence.
pub(super) fn sdk_attempt_count(code: &str) -> u32 {
    if SDK_RETRIED_CLASSES.contains(&handler_error_code(code)) {
        SDK_RETRIED_ATTEMPTS
    } else {
        SDK_SINGLE_ATTEMPT
    }
}

/// One refused answer's message as the SDK of the called service raises it: the message that
/// service worded, then that SDK's diagnostic of the call where this crate words one
/// ([`sdk_diagnostic`]).
pub(crate) fn sdk_message(signing_name: &str, status: u16, code: &str, message: &str) -> String {
    sdk_message_of(signing_name, None, None, status, code, message)
}

/// What an AWS SDK states in place of a message for a refusal the called service worded NONE
/// for: its own sentence naming the error code the answer carried, which is then the whole of
/// what the exception says about the refusal.
///
/// A service may answer a modelled error whose message member it leaves empty — the member is
/// optional on nearly every AWS error shape — and the SDK still has to raise an exception with
/// a message, so it states the code it was given. Read from the recorded `ResourceStatusReason`
/// of an `AWS::XRay::ResourcePolicy` whose declared document that service will not take (in the
/// behavioral corpus `simparity-behavioral-aws-v1`, check `cloudformation__xray.deploy-xray-
/// resource-policy-non-json-document-rejected`, whose reason reads `Resource handler returned
/// message: "Invalid request provided: Service returned error code
/// MalformedPolicyDocumentException (Service: XRay, Status Code: 400, Request ID: …)"`), where
/// the sentence stands exactly where the service's own would have.
///
/// It is the SDK's, so it is stated once here rather than per service, and it is stated only
/// for an answer that NAMED an error: an answer that named none carries no code to report
/// ([`UNNAMED_CODE_PREFIX`]), and the diagnostic of the call is then all there is.
fn message_for_an_unworded_refusal(code: &str) -> Option<String> {
    if code.starts_with(UNNAMED_CODE_PREFIX) {
        return None;
    }
    Some(format!("Service returned error code {code}"))
}

/// The message an SDK raises for `message` as the called service worded it: the service's own
/// sentence, or — where it worded none — the SDK's own sentence naming the code
/// ([`message_for_an_unworded_refusal`]).
///
/// The ONE place that stands in for a missing message, so the two composers below cannot word
/// it differently.
fn sdk_worded_message<'a>(code: &str, message: &'a str) -> ::std::borrow::Cow<'a, str> {
    if message.is_empty() {
        if let Some(stated) = message_for_an_unworded_refusal(code) {
            return ::std::borrow::Cow::Owned(stated);
        }
    }
    ::std::borrow::Cow::Borrowed(message)
}

/// [`sdk_message_of`] for a provider that states the SDK name its own client reports the
/// called service under ([`sdk_diagnostic_as`]).
pub(crate) fn sdk_message_as(
    sdk_service: Option<&str>,
    signing_name: &str,
    operation: Option<&str>,
    status: u16,
    code: &str,
    message: &str,
) -> String {
    let message = sdk_worded_message(code, message);
    match sdk_diagnostic_as(sdk_service, signing_name, operation, None, status, code) {
        Some(diagnostic) if message.is_empty() => diagnostic,
        Some(diagnostic) => format!("{message} {diagnostic}"),
        None => message.to_string(),
    }
}

/// The member an error DOCUMENT attributes its refusal to, as the wire spells that member:
/// the value a service that reports which input parameter was at fault carries beside its
/// message (Amazon MSK's `BadRequestException$InvalidParameter`, `jsonName:
/// invalidParameter`).
const ATTRIBUTED_PARAMETER_MEMBER: &str = "invalidParameter";

/// The CALLS whose provider states the attributed member after the SDK's own diagnostic,
/// keyed by the OPERATION the refused call named.
///
/// A service that reports WHICH input parameter it refused reports it as a member of its error
/// shape, and most providers report the message alone. One that states it quotes it at the END
/// of what it reports, past the SDK's diagnostic — and whether a provider does is the
/// PROVIDER's, not the service's: Amazon MSK's serverless-cluster provider states it where
/// that service's configuration provider does not, which is why this is per operation, exactly
/// as [`SDK_PROVIDER_SHAPES`] is.
///
/// Read from the recorded `ResourceStatusReason` of an `AWS::MSK::ServerlessCluster` refused
/// for its client authentication (in the behavioral corpus `simparity-behavioral-aws-v1`,
/// check `cloudformation__kafka.deploy-cfn-msk-serverless-cluster-rejects-iam-auth-disabled`,
/// whose reason closes the quoted message `… (SDK Attempt Count: …) 'clientAuthentication'`),
/// against the `AWS::MSK::Configuration` reason beside it, which closes at the diagnostic
/// although that service attributes its refusal to `kafkaVersions` just the same.
const SDK_ATTRIBUTED_PARAMETER_CALLS: &[(&str, &str)] = &[("kafka", "CreateClusterV2")];

/// What such a provider adds to the message for a refusal `document` attributes to an input
/// member: that member, quoted, or `None` for a call whose provider words none and for an
/// answer that attributed its refusal to nothing.
pub(super) fn attributed_parameter(
    signing_name: &str,
    operation: Option<&str>,
    document: &Value,
) -> Option<String> {
    let operation = operation?;
    if !SDK_ATTRIBUTED_PARAMETER_CALLS
        .iter()
        .any(|(name, called)| *name == signing_name && *called == operation)
    {
        return None;
    }
    let parameter = document
        .get(ATTRIBUTED_PARAMETER_MEMBER)
        .and_then(Value::as_str)
        .filter(|parameter| !parameter.is_empty())?;
    Some(format!("'{parameter}'"))
}

/// The CALLS whose provider states the REFUSED ANSWER'S OWN BODY between the service's
/// sentence and the SDK's diagnostic, keyed by the OPERATION the refused call named.
///
/// Whether a provider states it is the PROVIDER's, exactly as the diagnostic's shape is
/// ([`SDK_PROVIDER_SHAPES`]) and as the attributed member above is: most providers report the
/// sentence and the diagnostic alone, and one that was built to log what the service answered
/// carries the serialized refusal between them.
///
/// Read from the recorded `ResourceStatusReason` of an `AWS::Backup::LegalHold` whose declared
/// `DateRange` reaches into the future (the reason cited on that type's rows in
/// [`SDK_PROVIDER_SHAPES`]), where the sentence is followed by
/// `Response body: {"Code":…,"Context":…,"Type":…}` and then by the diagnostic.
const SDK_RESPONSE_BODY_CALLS: &[(&str, &str)] = &[("backup", "CreateLegalHold")];

/// The lead that segment opens with, which is fixed text.
const RESPONSE_BODY_LEAD: &str = "Response body: ";

/// The members such a provider writes out of the refused answer, in the order it writes them:
/// the error's own `Code`, the `Context` it attributes itself to and its `Type`. A member the
/// answer does not carry is written as JSON `null` — the names are the provider's, not the
/// answer's, so the body it logs carries all of them whatever the service sent.
const RESPONSE_BODY_MEMBERS: &[&str] = &["Code", "Context", "Type"];

/// What such a provider states between the message and the diagnostic for a refusal
/// `document`: that answer's own body, as the provider serializes it — `None` for a call
/// whose provider states none ([`SDK_RESPONSE_BODY_CALLS`]).
fn response_body(
    signing_name: &str,
    operation: Option<&str>,
    document: &Value,
) -> Option<String> {
    let operation = operation?;
    if !SDK_RESPONSE_BODY_CALLS
        .iter()
        .any(|(name, called)| *name == signing_name && *called == operation)
    {
        return None;
    }
    let members: Vec<String> = RESPONSE_BODY_MEMBERS
        .iter()
        .map(|member| {
            let value = document.get(*member).cloned().unwrap_or(Value::Null);
            format!("{}:{value}", Value::String((*member).to_string()))
        })
        .collect();
    Some(format!("{RESPONSE_BODY_LEAD}{{{}}}", members.join(",")))
}

/// [`sdk_message_of`] for a provider that also states the refused answer's own body, between
/// the service's sentence and the SDK's diagnostic ([`response_body`]).
///
/// The ONE composer of a refused call's message for callers that hold the answer document, so
/// the segment cannot be placed on one side of the diagnostic here and the other side there.
pub(super) fn sdk_message_with_body(
    signing_name: &str,
    operation: Option<&str>,
    uri: Option<&str>,
    status: u16,
    code: &str,
    message: &str,
    document: &Value,
) -> String {
    let worded = sdk_worded_message(code, message);
    let message = match response_body(signing_name, operation, document) {
        Some(body) if worded.is_empty() => body,
        Some(body) => format!("{worded} {body}"),
        None => worded.to_string(),
    };
    match sdk_diagnostic(signing_name, operation, uri, status, code) {
        Some(diagnostic) if message.is_empty() => diagnostic,
        Some(diagnostic) => format!("{message} {diagnostic}"),
        None => message,
    }
}

/// [`sdk_message`] for a caller that knows WHICH operation of that service it called, which
/// is part of the diagnostic some SDKs word ([`SdkDiagnostic::Operation`]), and on WHICH URI,
/// which is what says which of the services sharing one signing name answered it
/// ([`SDK_SHARED_NAME_PREFIXES`]).
pub(crate) fn sdk_message_of(
    signing_name: &str,
    operation: Option<&str>,
    uri: Option<&str>,
    status: u16,
    code: &str,
    message: &str,
) -> String {
    let message = sdk_worded_message(code, message);
    match sdk_diagnostic(signing_name, operation, uri, status, code) {
        Some(diagnostic) if message.is_empty() => diagnostic,
        Some(diagnostic) => format!("{message} {diagnostic}"),
        None => message.to_string(),
    }
}

/// Each `HandlerErrorCode` a provider's refusal is reported under, with the fragments an
/// owning service's own error CODE carries when the refusal falls in that class.
///
/// The classes are the model's own `HandlerErrorCode` values
/// ([`crate::ops::types::HANDLER_ERROR_CODE_VALUES`], which the tests below hold every
/// class here to), and that is what a client reads to decide whether a failed resource is
/// worth retrying — a throttled create is, a malformed declaration never is. The class is
/// decided by the error CODE the owning service answered, the value a client of that
/// service branches on, and never by message text a request can influence.
///
/// Walked in order, so a code carrying more than one fragment takes the first: the narrower
/// class comes before the wider one it reads like (`RequestLimitExceeded` is throttling, not
/// an exhausted quota).
pub(super) const HANDLER_ERROR_CLASSES: &[(&str, &[&str])] = &[
    (
        "AccessDenied",
        &["AccessDenied", "Forbidden", "Unauthorized", "AuthorizationError"],
    ),
    (
        "InvalidCredentials",
        &["InvalidClientTokenId", "SignatureDoesNotMatch", "ExpiredToken"],
    ),
    (
        "Throttling",
        &["Throttl", "TooManyRequests", "RequestLimitExceeded", "SlowDown"],
    ),
    (
        "ServiceLimitExceeded",
        &["LimitExceeded", "QuotaExceeded", "TooManyEntries"],
    ),
    (
        HANDLER_ERROR_ALREADY_EXISTS,
        &[
            "AlreadyExists",
            "AlreadyOwnedBy",
            "Duplicate",
            // A service that states the collision WITHOUT the word "Already": an identifier the
            // account already holds is `ResourceExistsException` for AWS Secrets Manager, AWS
            // Transfer Family and Amazon QuickSight alike
            // (`smithy_query(query="shape",shape="ResourceExistsException")` on each of those
            // models documents it "A resource with the ID you requested already exists."), and
            // what a client branches on is the class rather than the spelling — so that code is
            // the already-exists class however the service worded it. The fragment is the whole
            // of `ResourceExists` rather than `Exists` alone, because a code saying a resource
            // does NOT exist carries that word too (Amazon CloudFront's
            // `NoSuchFunctionExists`, Amazon WorkDocs' `EntityNotExistsException`) and belongs
            // to the not-found class below.
            "ResourceExists",
        ],
    ),
    (
        HANDLER_ERROR_NOT_FOUND,
        &["NotFound", "NoSuch", "DoesNotExist"],
    ),
    (
        "ResourceConflict",
        &["Conflict", "InUse", "InvalidState", "Concurrent"],
    ),
    (
        HANDLER_ERROR_INTERNAL_FAILURE,
        &["InternalFailure", "SerializationException"],
    ),
    (
        "GeneralServiceException",
        &[
            "InternalError",
            "InternalServerError",
            "ServiceUnavailable",
            "ServiceFailure",
            // A call the owning service would not carry out because the resource it manages
            // still HOLDS content (Amazon S3's `BucketNotEmpty` for a bucket that still has
            // objects in it): the declaration is well formed and the provider asked for
            // exactly what the stack said, so what it passes on is the called service's own
            // exception rather than a fault it found in the request — and, like every other
            // class here, a condition that clears on its own once that content is gone,
            // which is why the SDK retried the call ([`SDK_RETRIED_CLASSES`]).
            "NotEmpty",
        ],
    ),
];

/// The class a refusal falls in when nothing above matches: the owning service refused the
/// request the declaration asked for, which is what every validation refusal is.
///
/// Read by [`crate::state::provisioner::Provisioner::handler_message`] too: it is the class whose
/// own wording some providers carry inside the message.
pub(crate) const HANDLER_ERROR_INVALID_REQUEST: &str = "InvalidRequest";

/// The class a refusal that the resource's NAME is already in use falls in — the one class
/// CloudFormation's own record of the account and Region can say more about than the service
/// that answered it ([`already_managed_reason`]).
///
/// Read by [`crate::state::provisioner::Provisioner::handler_error_class`] too: it is the
/// class a provider that maps its owning service's own CONFLICT exception onto this one
/// reports a name collision under.
pub(in crate::state) const HANDLER_ERROR_ALREADY_EXISTS: &str = "AlreadyExists";

/// The class a refusal that says the owning service holds NO SUCH RESOURCE falls in — the one
/// class that is evidence about the resource rather than about the request: the service answers
/// it because there is nothing under that identifier for a call to act on.
///
/// Read by the WALK too ([`crate::state::provisioning::Materialised::absent_from_owning_service`]):
/// a change refused under this class reached no resource, so neither it nor its revert altered
/// anything in that service.
pub(crate) const HANDLER_ERROR_NOT_FOUND: &str = "NotFound";

/// The resource-provider plugin's own INTERNAL-FAILURE class.
///
/// Read by [`crate::state::provisioner::Provisioner::handler_error_class`] too: it is the
/// class a provider that maps none of the owning service's own error codes reports a
/// refusal under, where that provider's plugin falls back to this one rather than to the
/// class for a service that failed ([`HANDLER_ERROR_SERVICE_FAILED`]).
pub(crate) const HANDLER_ERROR_INTERNAL_FAILURE: &str = "InternalFailure";

/// The lowest HTTP status that is the owning SERVICE failing rather than the request being
/// wrong, for an answer that carried no error code at all ([`UNNAMED_CODE_PREFIX`]).
pub(super) const SERVER_ERROR_STATUS: u16 = 500;

/// The class an answer that named no error at all falls in when its status says the owning
/// service failed rather than that the request was wrong.
///
/// Read by [`crate::state::provisioner::Provisioner::handler_error_class`] too: it is the
/// class a provider that maps none of the owning service's own error codes reports a refusal
/// under, whatever the code itself reads like.
pub(crate) const HANDLER_ERROR_SERVICE_FAILED: &str = "GeneralServiceException";

/// The class a provider reports a resource THAT DID NOT STABILIZE under: the owning service
/// accepted the call and then settled the resource somewhere the provider does not serve it
/// from, which is the condition the resource-provider plugin has this `HandlerErrorCode` of
/// its own for.
///
/// It is not a code any AWS service answers, so it is never mistaken for one of theirs, and it
/// is a provider's class rather than this algorithm's: which of the two classes a provider
/// reports a resource it could not bring up under is stated per type beside the rest of the
/// per-type half of provisioning
/// ([`crate::state::provisioner::Provisioner::reported_failure_class`]).
pub(crate) const HANDLER_ERROR_NOT_STABILIZED: &str = "NotStabilized";

/// The `HandlerErrorCode` an owning service's refusal is reported under — see
/// [`HANDLER_ERROR_CLASSES`].
///
/// Read by the per-type arms too, for a provider whose own wording of a refusal is the wording
/// of ONE class's exception: the class decides whether that wording applies, so the arm asks
/// the same question of the same code this does
/// ([`crate::state::provisioner::call_firewall_association`]).
pub(in crate::state) fn handler_error_code(code: &str) -> &'static str {
    // A refusal the resource PROVIDER classified itself, before any service answered: its
    // class travels as its code ([`tagging_denial::UNAUTHORIZED_TAGGING_OPERATION`]), so
    // there is nothing of an owning service's spelling to read it off.
    if code == tagging_denial::UNAUTHORIZED_TAGGING_OPERATION {
        return tagging_denial::UNAUTHORIZED_TAGGING_OPERATION;
    }
    if let Some(status) = code.strip_prefix(UNNAMED_CODE_PREFIX) {
        // An answer that named no error at all: only the status it came back with says
        // whether the service failed or the request was refused.
        return match status.parse::<u16>() {
            Ok(status) if status >= SERVER_ERROR_STATUS => HANDLER_ERROR_SERVICE_FAILED,
            _ => HANDLER_ERROR_INVALID_REQUEST,
        };
    }
    HANDLER_ERROR_CLASSES
        .iter()
        .find(|(_, fragments)| fragments.iter().any(|fragment| code.contains(fragment)))
        .map_or(HANDLER_ERROR_INVALID_REQUEST, |(class, _)| *class)
}

/// One refusal of the REQUEST as the resource-provider plugin's own invalid-request exception
/// words it: `Invalid request provided: <label><the service's sentence and its SDK's diagnostic
/// of the call>`.
///
/// A provider written against that plugin re-raises such a refusal as that exception, and
/// states inside it what IT was doing — the type it manages, or the call it was making — which
/// is `label`, carrying its own separator. A refusal of any OTHER class is passed on as the
/// owning service worded it, because the wording belongs to that one exception class.
///
/// The class is the one CloudFormation reports the failure under ([`handler_error_code`]) —
/// decided by the error CODE that service answered, never by message text a request can
/// influence — so this wording and the `HandlerErrorCode` the event carries cannot disagree.
///
/// Spelled once for every provider that words it ([`logs_resources`], [`ecs_task_definition`],
/// [`crate::state::provisioner::ecs_capacity_providers`]), so the class guard and the wording
/// cannot drift between them.
pub(in crate::state) fn invalid_request_exception(label: &str, refusal: Refusal) -> Refusal {
    if handler_error_code(&refusal.code) != HANDLER_ERROR_INVALID_REQUEST {
        return refusal;
    }
    Refusal {
        message: format!(
            "{}{label}{}",
            crate::state::provisioner::INVALID_REQUEST_PROVIDED,
            refusal.message,
        ),
        code: refusal.code,
    }
}

/// The `ResourceStatusReason` the event for a resource its provider refused to act on
/// carries: "Success/failure message associated with the resource".
///
/// CloudFormation does not report its own words for such a failure — it reports the
/// provider's, quoted, beside the token of the resource request it answered and the
/// `HandlerErrorCode` class that refusal falls in ([`handler_error_code`]), so a client
/// reads WHY the resource failed and whether the failure is of a kind worth retrying.
///
/// The token is this resource request's own, minted per request as every identifier this
/// service hands out is.
///
/// `owner` is the provisioner of the type whose resource failed, because the message inside
/// the quotes is the type's HANDLER's
/// ([`crate::state::provisioner::Provisioner::handler_message`]): for a type whose provider words a
/// refusal through the class it put it in, that wording is part of what CloudFormation
/// quotes. A type this emulator has no provisioner for reports the refusal as it came.
///
/// `identifier` is the resource the refusal is about, as its owning service knows it: a
/// provider that names the resource in its own report of a refusal — a bucket whose name is
/// already taken ([`s3_bucket::handler_message`]) — states it from here, so the event says
/// WHICH resource the refusal was about.
///
/// A type CloudFormation provisions ITSELF has no provider answer to quote, and its failure is
/// therefore reported in CloudFormation's own words with no envelope around them
/// ([`own_failure_reason`]) — and so is a refusal a type's provider MAPS NONE of, which is that
/// service's own exception raised through the provider rather than the provider's answer
/// ([`Owner::reports_a_refusal_through_a_provider`]).
///
/// One refusal is wrapped a second time inside the envelope: the denial of a handler's TAGGING
/// call, which the plugin states its own guidance about around the answer it was handed
/// ([`tagging_denial`]).
pub(in crate::state) fn handler_failure_reason(owner: Option<Owner>, refusal: &Refusal, identifier: &str) -> String {
    // A type CloudFormation provisions itself, and a refusal the type's provider maps none of:
    // no provider answered for the resource, so there is nothing to quote and the refusal stands
    // as it reads.
    if owner.is_some_and(|owner| !owner.reports_a_refusal_through_a_provider(&refusal.code)) {
        return own_failure_reason(refusal);
    }
    let message = stated_message(refusal);
    let class = match owner {
        Some(owner) => owner.handler_error_class(&refusal.code, handler_error_code(&refusal.code)),
        None => handler_error_code(&refusal.code),
    };
    // The token of the resource request this refusal answered, minted here because this is
    // where that request ends: it is reported once as the `RequestToken` of the event and
    // again inside the message of a provider that words it there
    // ([`crate::state::provisioner::Provisioner::handler_message`]), and the two are the same
    // request, so they are the same token.
    let token = crate::state::new_request_id();
    let message = match owner {
        // The bucket provider's own wording, which lives beside this algorithm for the
        // reason [`s3_bucket`] records.
        Some(Owner::Builtin(Provisioner::S3Bucket)) => {
            s3_bucket::handler_message(class, identifier, message)
        }
        Some(provisioner) => provisioner.handler_message(class, &refusal.code, message, &token),
        None => message.to_string(),
    };
    // A denied TAGGING call is the one refusal the plugin states guidance of its own about,
    // around the handler's answer as it quotes one ([`tagging_denial`]): the inner answer
    // stays quoted inside the outer quoting below, which is why the reason carries the
    // opener twice.
    let message = if class == tagging_denial::UNAUTHORIZED_TAGGING_OPERATION {
        tagging_denial::tagging_permission_message(&handler_returned_message(&message))
    } else {
        message
    };
    // The class is reported where the type's provider reports one
    // ([`Owner::reports_the_handler_error_class`]); the answer of one whose recorded reason
    // closes at the request token is quoted without it.
    if owner.is_some_and(|owner| !owner.reports_the_handler_error_class()) {
        return unclassified_provider_message(&message, &token);
    }
    quoted_provider_message(&message, &token, class)
}

/// The `ResourceStatusReason` the event for a resource whose own PROVIDER reported that it is
/// not going to reach the state the deployment waited for carries — a load balancer the owning
/// service settled in a state it serves no traffic in, a link that service settled `FAILED`.
///
/// It is the same answer [`handler_failure_reason`] reports: a provider's, which CloudFormation
/// does not restate in its own words but QUOTES, beside the token of the resource request it
/// answered and the `HandlerErrorCode` class it falls in. What differs is only where the
/// provider's sentence came from — a read of the resource rather than a refused call — so the
/// envelope is built from the same parts, and a client classifying the failure reads one shape
/// however the provider arrived at it.
///
/// The class is the PROVIDER's own classification of what it reported: a provider whose
/// report is that the resource did not stabilize puts it in the plugin's class for exactly
/// that ([`HANDLER_ERROR_NOT_STABILIZED`]), while one that passes on the owning service's own
/// failure to bring an accepted resource up puts it in the class for a service that failed
/// ([`HANDLER_ERROR_SERVICE_FAILED`]) — nothing about the request was wrong either way. Which
/// of the two a type's provider reports is that provider's and cannot be derived from the
/// resource, so it is stated per type
/// ([`crate::state::provisioner::Provisioner::reported_failure_class`]).
///
/// A type CloudFormation provisions ITSELF, and one backed by a provider of the client's own
/// (a custom resource, whose answer carries no provider CloudFormation stands behind), has no
/// resource provider to quote, so its report stands as it reads ([`own_failure_reason`]).
///
/// That is where this parts company with [`handler_failure_reason`], which is asked only where
/// a provider call was made and therefore quotes an owner it does not recognise as well: an
/// answer reported for a type with NO owner at all reaches this one — a custom resource's own
/// FAILED response travels as a readiness answer — and such a report is nobody's provider's, so
/// it is left unquoted rather than attributed to one.
pub(in crate::state) fn handler_reported_failure_reason(
    owner: Option<Owner>,
    reported: &str,
) -> String {
    if !owner.is_some_and(Owner::reported_by_a_resource_provider) {
        return reported.to_string();
    }
    // The guard above answered for every type with no provider to quote, so what is left is a
    // provider's own report and its own classification of it.
    let Some(owner) = owner else {
        return reported.to_string();
    };
    let class = owner.reported_failure_class();
    // Minted here for the reason [`handler_failure_reason`] records: this is where the resource
    // request ends, and the token reported is that request's own.
    let token = crate::state::new_request_id();
    quoted_provider_message(reported, &token, class)
}

/// One provider's answer in the envelope CloudFormation reports a resource provider's answer
/// in: the message quoted, the token of the resource request it answered, and the class that
/// answer falls in.
///
/// Stated once, because the two reports that carry it — a refused call
/// ([`handler_failure_reason`]) and a resource that will not come up
/// ([`handler_reported_failure_reason`]) — are the same envelope around a different sentence,
/// and a client parses the one shape.
fn quoted_provider_message(message: &str, token: &str, class: &str) -> String {
    format!(
        "{} (RequestToken: {token}, HandlerErrorCode: {class})",
        handler_returned_message(message),
    )
}

/// One answer of a resource provider as CloudFormation QUOTES it, with nothing of the
/// resource request around it: the opener and the answer in quotes.
///
/// Spelled once because it is reported at two depths — the envelope around a provider's answer
/// is this followed by the resource request's own parts, and a provider that wraps an answer
/// it was handed states the same opener again INSIDE that envelope
/// ([`tagging_denial::tagging_permission_message`]) — so a client parsing the one shape reads
/// both.
fn handler_returned_message(message: &str) -> String {
    format!("Resource handler returned message: \"{message}\"")
}

/// The same envelope from a provider that reports no CLASS with its answer
/// ([`Owner::reports_the_handler_error_class`]): the message quoted and the token of the
/// resource request it answered, and nothing after it.
fn unclassified_provider_message(message: &str, token: &str) -> String {
    format!("{} (RequestToken: {token})", handler_returned_message(message))
}

/// What a refusal STATES: the message it worded, or — for a service that worded none at all
/// but still named the error — the code it named, which is then all there is to report.
fn stated_message(refusal: &Refusal) -> &str {
    if refusal.message.is_empty() {
        refusal.code.as_str()
    } else {
        refusal.message.as_str()
    }
}

/// The `ResourceStatusReason` the event for a failed resource of a type CLOUDFORMATION
/// PROVISIONS ITSELF carries: the refusal exactly as it stands.
///
/// The envelope [`handler_failure_reason`] builds is CloudFormation QUOTING a resource
/// provider — the registry extension of the service that owns the type, whose answer
/// CloudFormation reports beside the token of the resource request it answered and the class
/// that answer falls in. A type CloudFormation deploys itself has no such provider: a nested
/// stack is created by CloudFormation's own `CreateStack` ([`nested_stack`]), so what fails
/// that resource is CloudFormation's own account of why the stack was not created and is
/// reported as it reads — with no quoting, no request token and no handler class, none of
/// which any provider supplied.
///
/// Only [`handler_failure_reason`] decides this, from the type whose resource failed
/// ([`Owner::reported_by_a_resource_provider`]), so the question is asked once wherever a
/// refusal is recorded.
fn own_failure_reason(refusal: &Refusal) -> String {
    stated_message(refusal).to_string()
}

/// CLOUDFORMATION's own reason for a create the owning service refused because the name is
/// already in use AND a live stack of this Region is what manages the resource holding it, or
/// `None` where the refusal is not that.
///
/// The service that owns a type arbitrates its own namespace, and a name already in use is
/// what it answers the `AlreadyExists` class for ([`handler_error_code`]) — but CloudFormation
/// knows something that service cannot: WHICH STACK manages the resource that holds the name.
/// Where the holder is one of this Region's stacks, the resource's event therefore carries
/// CloudFormation's own sentence naming that stack
/// ([`crate::state::physical_name::already_exists_in_stack`]) instead of the owning service's report
/// about its own namespace, which is the actionable half of the failure. A name no stack of
/// the Region manages is nothing CloudFormation can add to — a name another account holds, or
/// one a client took outside any stack — so that service's own message stands.
///
/// That sentence is about a physical NAME, so it is reported only for a resource whose
/// identifier the DECLARATION names ([`crate::state::template::name_property`]). A resource whose
/// identifier no property of its declaration states is one no template named: its identifier is
/// the identity of a resource an account, a registry or a parent holds at most one of — the
/// registry an `AWS::ECR::SigningConfiguration` configures, the account an
/// `AWS::ApplicationSignals::GroupingConfiguration` groups — and there is no name the caller
/// asked for to report as taken, so what the resource's event carries is the HANDLER's own
/// already-exists report ([`handler_failure_reason`]), which says that a resource of that type
/// is already there.
///
/// Asked at the refusal rather than ahead of the create for the reason
/// [`crate::state::physical_name`] records: a create the owning service ACCEPTS under a name one of
/// this Region's stacks holds is a deployment that got the resource it declared, and nothing
/// of CloudFormation's turns it into a failure.
pub(super) fn already_managed_reason(
    resource: &StoredResource,
    stack: &StackProvenance,
    refusal: &Refusal,
) -> Option<String> {
    if handler_error_code(&refusal.code) != HANDLER_ERROR_ALREADY_EXISTS {
        return None;
    }
    crate::state::template::name_property(&resource.resource_type, &resource.properties)?;
    crate::state::physical_name::taken_by_another_stack(
        resource,
        &stack.managed_names,
        &stack.stack_id,
    )
        .map(|held| {
            crate::state::physical_name::already_exists_in_stack(
                &held.physical_resource_id,
                &held.stack_id,
            )
        })
}

/// The refusal the stack's SERVICE ROLE answers a call of `operation` on `signing_name`
/// with, or `None` where nothing refuses it — so a call the role's policies do not permit is
/// never made ([`crate::state::service_role`]).
///
/// What a client reads is the answer the called service would have given, because that is what
/// AWS reports: the provider makes the call with the role's credentials and the owning service
/// refuses it with HTTP 403, so what reaches the resource's event is that service's own
/// authorization sentence inside the diagnostic its SDK appends ([`sdk_message`]). The call
/// itself is not made — the decision is already known, and making it would create the very
/// resource the refusal says was not created. Its code is the class the denial is reported
/// under rather than the particular spelling each service gives that error, which is what tells
/// a client whether the failed resource is worth retrying: the one an unauthorized call falls
/// in ([`handler_error_code`]'s `AccessDenied` class) for every call but the one that APPLIES
/// the declaration's tags, which the provider files under the plugin's own tagging class
/// instead ([`tagging_denial`]) because that denial is cleared by adding tag permissions.
/// `operation` is `None` for a wire this cannot read an operation name off, which is judged by
/// nothing.
pub(super) fn denied_by_the_service_role(signing_name: &str, operation: Option<&str>) -> Option<Refusal> {
    let operation = operation?;
    let message = crate::state::service_role::refusal(signing_name, operation)?;
    // The call the handler was making is what decides WHICH refusal this is: a denied TAGGING
    // call is the one the provider classifies itself, under the plugin's own class for a
    // denial a client clears by adding tag permissions ([`tagging_denial`]). Every other
    // denied call is the general one, under the class an unauthorized call falls in.
    let code = if tagging_denial::applies_tags(operation) {
        tagging_denial::UNAUTHORIZED_TAGGING_OPERATION
    } else {
        crate::state::service_role::ACCESS_DENIED
    };
    Some(Refusal {
        message: sdk_message(signing_name, UNAUTHORIZED_STATUS, UNAUTHORIZED_CODE, &message),
        code: code.to_string(),
    })
}

/// The HTTP status a service answers a call the caller is not authorized to make with, which
/// is the status the diagnostic of its SDK states ("Status Code: 403").
const UNAUTHORIZED_STATUS: u16 = 403;

/// The ERROR CODE such an answer carries, which the diagnostic of an SDK that words one states:
/// the exception the services this emulator refuses on answer an unauthorized call with, as the
/// recorded diagnostic of a refused provider call carries it (`Status Code: 403; Error Code:
/// AccessDeniedException`, the `bedrock`/`CreateSession` row of [`SDK_SHARED_NAME_SERVICES`]).
///
/// It is NOT the `HandlerErrorCode` CLASS CloudFormation files the failure under
/// ([`crate::state::service_role::ACCESS_DENIED`], the refusal's own code): a class says
/// whether the resource is worth retrying, where this is the called service's exception — and
/// the class this code falls in ([`handler_error_code`]) is that same one, so what the envelope
/// reports and what the diagnostic names stay one decision.
const UNAUTHORIZED_CODE: &str = "AccessDeniedException";

#[cfg(test)]
mod tests {
    use super::*;

    /// Every service this table names reports a refused call as the SDK of that service
    /// raises it: the service's own sentence, then the diagnostic naming that service, the
    /// refusal's HTTP status and the call's own request id. The rows differ along the status
    /// and the class of the refusal, which is what decides how many attempts the SDK made.
    ///
    /// The envelope is read off the composed message rather than off a second literal of the
    /// format, so the test fails on a service the table forgets rather than on a wording it
    /// re-states: the request id is per call and is checked for presence, not for a value.
    #[test]
    fn a_refused_call_is_reported_as_its_sdk_raises_it() {
        // (the signing name, the name its SDK reports the service under, the status, the
        // error code, the attempts that code's class makes).
        let cases: &[(&str, &str, u16, &str, u32)] = &[
            // AWS FIS answers `ResourceNotFoundException` (404) for an experiment template or
            // an action its own catalogue does not hold, `ValidationException` (400) for input
            // outside its constraints, `ConflictException` (409) for a configuration that
            // exists and `ServiceQuotaExceededException` (402) for an exhausted quota — the
            // four errors its create operations model.
            (
                crate::state::provisioner::FIS_SIGNING_NAME,
                "Fis",
                404,
                "ResourceNotFoundException",
                SDK_SINGLE_ATTEMPT,
            ),
            (
                crate::state::provisioner::FIS_SIGNING_NAME,
                "Fis",
                400,
                "ValidationException",
                SDK_SINGLE_ATTEMPT,
            ),
            (
                crate::state::provisioner::FIS_SIGNING_NAME,
                "Fis",
                409,
                "ConflictException",
                SDK_SINGLE_ATTEMPT,
            ),
            (
                crate::state::provisioner::FIS_SIGNING_NAME,
                "Fis",
                402,
                "ServiceQuotaExceededException",
                SDK_RETRIED_ATTEMPTS,
            ),
            // Two services of the same shape, so the rule is read over more than one entry of
            // the table.
            ("lambda", "Lambda", 404, "ResourceNotFoundException", SDK_SINGLE_ATTEMPT),
            ("events", "EventBridge", 400, "ValidationException", SDK_SINGLE_ATTEMPT),
        ];
        for (signing_name, sdk_service, status, code, attempts) in cases {
            let sentence = "the service's own sentence.";
            let reported = sdk_message(signing_name, *status, code, sentence);
            let opening = format!("{sentence} (Service: {sdk_service}, Status Code: {status}, Request ID: ");
            assert!(
                reported.starts_with(&opening),
                "case {signing_name:?}/{code:?}: expected the report to open {opening:?}, got \
                 {reported:?}"
            );
            let closing = format!(") (SDK Attempt Count: {attempts})");
            assert!(
                reported.ends_with(&closing),
                "case {signing_name:?}/{code:?}: expected the report to close {closing:?}, got \
                 {reported:?}"
            );
            let request_id = reported
                .strip_prefix(opening.as_str())
                .and_then(|rest| rest.strip_suffix(closing.as_str()))
                .unwrap_or_default();
            assert!(
                !request_id.is_empty(),
                "case {signing_name:?}/{code:?}: expected the diagnostic to carry a request \
                 id, got {reported:?}"
            );
        }
    }

    /// RULE: a service whose SDK words the bare ENVELOPE reports a refused call as its own
    /// sentence followed by that envelope alone — the service as its SDK names it, the HTTP
    /// status it answered and the call's own request id — and nothing past the closing
    /// parenthesis, where the attempt-counting shape above states how many attempts it made.
    ///
    /// The rows differ along what the rule generalises over: which service of that shape is
    /// called, and the status and the class of the refusal — a class the SDK RETRIES included,
    /// since no attempt count is worded whatever the class.
    #[test]
    fn a_refused_call_of_an_envelope_worded_service_carries_no_attempt_count() {
        // (the signing name, the name its SDK reports the service under, the status, the
        // error code).
        let cases: &[(&str, &str, u16, &str)] = &[
            (
                crate::state::provisioner::CODEBUILD_SIGNING_NAME,
                "CodeBuild",
                400,
                "InvalidInputException",
            ),
            (
                crate::state::provisioner::CODEBUILD_SIGNING_NAME,
                "CodeBuild",
                400,
                "ResourceAlreadyExistsException",
            ),
            (
                crate::state::provisioner::CODEBUILD_SIGNING_NAME,
                "CodeBuild",
                402,
                "AccountLimitExceededException",
            ),
            // One more service of the same shape, so the rule is read over more than one entry
            // of the table.
            ("appconfig", "AppConfig", 400, "BadRequestException"),
        ];
        for (signing_name, sdk_service, status, code) in cases {
            let sentence = "the service's own sentence.";
            let reported = sdk_message(signing_name, *status, code, sentence);
            let opening =
                format!("{sentence} (Service: {sdk_service}, Status Code: {status}, Request ID: ");
            let request_id = reported
                .strip_prefix(opening.as_str())
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or_else(|| {
                    panic!(
                        "case {signing_name:?}/{code:?}: expected the report to open {opening:?} \
                         and close on the call's id, got {reported:?}"
                    )
                });
            assert!(
                !request_id.is_empty() && !request_id.contains(' '),
                "case {signing_name:?}/{code:?}: expected the diagnostic to carry this call's \
                 own request id, got {reported:?}"
            );
            assert!(
                !reported.contains("SDK Attempt Count"),
                "case {signing_name:?}/{code:?}: expected no attempt count on this shape, got \
                 {reported:?}"
            );
        }
    }

    /// A provider that LOGS what the called service answered states that answer's OWN body
    /// between the service's sentence and the SDK's diagnostic: the fixed lead, the members
    /// that provider writes out in its own order — each one the answer did not carry written
    /// as JSON `null` — and then the diagnostic shape that provider words, with no further
    /// segment. A call whose provider logs no body carries the sentence and the diagnostic
    /// alone, whatever the answer held: the segment is the PROVIDER's, not the answer's.
    ///
    /// The rows differ along what the rule generalises over: which of the logged members the
    /// refused answer carried, whether it carried one the provider does not log, and the status
    /// and error code of the refusal — which the diagnostic's own frame states. The values are
    /// this test's own: what is pinned is the FRAME, which is fixed text, and the places the
    /// answer's own values are read into. The request id is per call, so it is checked for
    /// presence rather than for a value.
    #[test]
    fn a_provider_that_logs_the_answer_states_its_body_before_its_diagnostic() {
        // The call whose provider logs the body ([`SDK_RESPONSE_BODY_CALLS`]), read off the
        // table so the rows cannot pin a call it does not carry.
        const SIGNING_NAME: &str = "backup";
        const LOGGED_CALL: &str = "CreateLegalHold";
        assert!(
            SDK_RESPONSE_BODY_CALLS.contains(&(SIGNING_NAME, LOGGED_CALL)),
            "expected the table to carry {SIGNING_NAME:?}/{LOGGED_CALL:?}, it carries \
             {SDK_RESPONSE_BODY_CALLS:?}"
        );
        let sentence = "the service's own sentence.";
        // (the case, the refusal as the called service answered it, the status, the code, the
        // body the provider logs for that answer).
        let cases: Vec<(&str, Value, u16, &str, &str)> = vec![
            (
                "an answer carrying every member the provider logs",
                ::serde_json::json!({
                    "Code": "ERROR_9001",
                    "Context": "the declared window",
                    "Type": "USER",
                }),
                400,
                "InvalidParameterValueException",
                r#"{"Code":"ERROR_9001","Context":"the declared window","Type":"USER"}"#,
            ),
            (
                "an answer carrying only the error's own code",
                ::serde_json::json!({ "Code": "ERROR_9001" }),
                400,
                "InvalidParameterValueException",
                r#"{"Code":"ERROR_9001","Context":null,"Type":null}"#,
            ),
            (
                "an answer carrying none of them",
                ::serde_json::json!({}),
                400,
                "InvalidParameterValueException",
                r#"{"Code":null,"Context":null,"Type":null}"#,
            ),
            (
                "an answer carrying a member the provider does not log",
                ::serde_json::json!({
                    "Code": "ERROR_9001",
                    "Context": "the declared window",
                    "Type": null,
                    "Message": "the service's own sentence.",
                }),
                400,
                "InvalidParameterValueException",
                r#"{"Code":"ERROR_9001","Context":"the declared window","Type":null}"#,
            ),
            (
                "a refusal of another status and class",
                ::serde_json::json!({ "Code": "ERROR_2103", "Context": "the named hold" }),
                404,
                "ResourceNotFoundException",
                r#"{"Code":"ERROR_2103","Context":"the named hold","Type":null}"#,
            ),
        ];
        for (case, document, status, code, body) in &cases {
            let reported = sdk_message_with_body(
                SIGNING_NAME,
                Some(LOGGED_CALL),
                None,
                *status,
                code,
                sentence,
                document,
            );
            let opening = format!(
                "{sentence} {RESPONSE_BODY_LEAD}{body} (Service: Backup; Operation: \
                 {LOGGED_CALL}; Status Code: {status}; Error Code: {code}; Request ID: "
            );
            assert!(
                reported.starts_with(&opening),
                "case {case:?}: expected the report to open {opening:?}, got {reported:?}"
            );
            let request_id = reported
                .strip_prefix(opening.as_str())
                .and_then(|rest| rest.strip_suffix(')'))
                .unwrap_or_default();
            assert!(
                !request_id.is_empty() && !request_id.contains(' '),
                "case {case:?}: expected the frame to close on this call's own request id, got \
                 {reported:?}"
            );
            assert!(
                !reported.contains("SDK Attempt Count"),
                "case {case:?}: expected no attempt count on this provider's shape, got \
                 {reported:?}"
            );
        }
        // The same answer, on calls whose provider logs no body at all: one more call of the
        // same provider's shape, and one wording the shape that service's own entry carries.
        for (case, operation) in [
            ("another call of the same provider's shape", "GetLegalHold"),
            ("a call wording the service's own shape", "CreateBackupPlan"),
        ] {
            let reported = sdk_message_with_body(
                SIGNING_NAME,
                Some(operation),
                None,
                400,
                "InvalidParameterValueException",
                sentence,
                &cases[0].1,
            );
            assert!(
                !reported.contains(RESPONSE_BODY_LEAD),
                "case {case:?}: expected no logged body for a call whose provider states none, \
                 got {reported:?}"
            );
            let opening = format!("{sentence} (Service: Backup");
            assert!(
                reported.starts_with(&opening),
                "case {case:?}: expected the sentence and the diagnostic alone, got {reported:?}"
            );
        }
    }
}
