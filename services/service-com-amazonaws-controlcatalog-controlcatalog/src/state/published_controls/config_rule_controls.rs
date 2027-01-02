// SPDX-License-Identifier: CC0-1.0

//! Further controls the catalog publishes over AWS Config managed rules, as data.
//!
//! The catalog publishes a control for every surface that governs a resource, and AWS
//! Config is the broadest of them: the catalog publishes a control per managed rule it
//! governs with, so `ListControls` narrowed to `AWS::Config::ConfigRule` — or to a single
//! managed rule identifier — answers from a table with one row per published rule. This
//! file holds rows for the services the parent module's table does not reach, in the SAME
//! [`super::ControlSeed`] form and read through the same [`super::published_controls`]
//! iterator, so the published table can keep growing by service without any one file
//! growing without bound. Nothing here is a special case: the handler and the seeder
//! treat these rows exactly like the parent's.
//!
//! Where the values come from, as the parent module's header states for every row:
//!
//! * `implementation_identifier` is the AWS Config managed rule identifier that
//!   implements the control, which is also the value an `Implementations.Identifiers`
//!   filter selects the control by.
//! * `name` and `description` are the implementing managed rule's own published title and
//!   description, which is what the catalog publishes for a control it publishes over an
//!   AWS Config managed rule: the first sentence is the control's published name,
//!   followed by the rule's own compliance criterion. They are reproduced, never
//!   re-worded or summarised.
//! * `designators` is empty on a row whose published designator this crate does not
//!   record: a designator is catalog content and a lookup key a client joins on, so one
//!   the catalog publishes but this crate does not record is left ABSENT rather than
//!   invented (the parent module's header states the same rule). Most are the catalog's own
//!   `CONFIG.{SERVICE}.DT.{N}` designators; where the catalog publishes a control under
//!   the implementing managed rule's OWN identifier instead, that identifier is the
//!   designator and the row records it as one.
//! * `parameters` is empty on every row here, because the parameters of a control an AWS
//!   Config managed rule implements are the RULE's input parameters, read through
//!   [`super::CONFIG_RULE_PARAMETERS`]; that list is also what each control's
//!   `ParameterRequirementSummary` summarises.
//! * `implements` names the common control in `super::super::published_ontology` the
//!   control implements. It is the COMMON_CONTROL mapping the catalog publishes for the
//!   control AND the objective whose framework cross-walk it inherits
//!   (`super::OBJECTIVE_FRAMEWORKS`), so every row here implements a common control whose
//!   cross-walk this catalog records; extending that cross-walk to further objectives is
//!   its own published content and not done here.
//!
//! A control whose published catalog record — the opaque identifier its ARN carries and
//! the instant the catalog publishes as its release time — this crate records is listed in
//! [`PUBLISHED_CONFIG_RULE_CATALOG_RECORDS`], read beside the parent table's records; one
//! it does not is served under an identifier minted from its slug and dated from that same
//! slug, which is all a control whose published record is not recorded can be served
//! under.

use super::*;

/// The controls the catalog publishes over the AWS Config managed rules named here.
pub(super) const PUBLISHED_CONFIG_RULE_CONTROLS: &[ControlSeed] = &[
    // --- certificates -------------------------------------------------------
    ControlSeed {
        slug: "acm-certificate-transparent-logging-enabled",
        name: "Checks if AWS Certificate Manager certificates have certificate \
               transparency logging enabled",
        description: "Checks if AWS Certificate Manager certificates have certificate \
                      transparency logging enabled. The rule is NON_COMPLIANT if \
                      CertificateTransparencyLoggingPreference is explicitly set \
                      DISABLED.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ACM_CERTIFICATE_TRANSPARENT_LOGGING_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the second of its detective controls over
        // ACM-managed certificates, beside `CONFIG.ACM.DT.1` and `CONFIG.ACM.DT.3`.
        designators: &["CONFIG.ACM.DT.2"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::CertificateManager::Certificate"],
        governed_providers: AWS,
        implements: "key-and-certificate-management-and-documentation",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- encryption at rest, across the services that store data ------------
    ControlSeed {
        slug: "ec2-ebs-encryption-by-default",
        name: "Checks if Amazon Elastic Block Store (EBS) encryption is enabled by default",
        description: "Checks if Amazon Elastic Block Store (EBS) encryption is enabled by \
                      default. The rule is NON_COMPLIANT if the encryption is not enabled.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EC2_EBS_ENCRYPTION_BY_DEFAULT"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fortieth of its detective controls over
        // Amazon EC2.
        designators: &["CONFIG.EC2.DT.40"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        // The volumes the account-level setting encrypts, which is the resource type the
        // catalog publishes this control as governing.
        governed_resources: &["AWS::EC2::Volume"],
        governed_providers: AWS,
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "eks-secrets-encrypted",
        name: "Checks if Amazon Elastic Kubernetes Service clusters are configured to have \
               Kubernetes secrets encrypted using AWS Key Management Service (KMS) keys",
        description: "Checks if Amazon Elastic Kubernetes Service clusters are configured \
                      to have Kubernetes secrets encrypted using AWS Key Management \
                      Service (KMS) keys. The rule is NON_COMPLIANT if an EKS cluster \
                      does not have an encryptionConfig resource containing secrets.",
        behavior: DETECTIVE,
        severity: HIGH,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EKS_SECRETS_ENCRYPTED"),
        control_tower_identifier: None,
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EKS::Cluster"],
        governed_providers: AWS,
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "api-gw-cache-enabled-and-encrypted",
        name: "Checks if all methods in Amazon API Gateway stages have cache enabled and \
               cache encrypted",
        description: "Checks if all methods in Amazon API Gateway stages have cache \
                      enabled and cache encrypted. The rule is NON_COMPLIANT if any \
                      method in an Amazon API Gateway stage is not configured to cache or \
                      the cache is not encrypted.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("API_GW_CACHE_ENABLED_AND_ENCRYPTED"),
        control_tower_identifier: None,
        // The catalog publishes this control under the implementing managed rule's own
        // identifier rather than under a `CONFIG.…` designator of its own: a designator is
        // published content, so the row records the one the catalog publishes.
        designators: &["API_GW_CACHE_ENABLED_AND_ENCRYPTED"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ApiGateway::Stage"],
        governed_providers: AWS,
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "sagemaker-endpoint-configuration-kms-key-configured",
        // The published text carries no article before the key, expands the abbreviation as
        // `(AWS KMS)` and quotes the rule's own `'KmsKeyId'` parameter name.
        name: "Checks if AWS Key Management Service (AWS KMS) key is configured for an \
               Amazon SageMaker endpoint configuration",
        description: "Checks if AWS Key Management Service (AWS KMS) key is configured for \
                      an Amazon SageMaker endpoint configuration. The rule is \
                      NON_COMPLIANT if 'KmsKeyId' is not specified for the Amazon \
                      SageMaker endpoint configuration.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("SAGEMAKER_ENDPOINT_CONFIGURATION_KMS_KEY_CONFIGURED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the second of its detective controls over
        // Amazon SageMaker.
        designators: &["CONFIG.SAGEMAKER.DT.2"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::SageMaker::EndpointConfig"],
        governed_providers: AWS,
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "backup-recovery-point-encrypted",
        name: "Checks if a recovery point is encrypted",
        description: "Checks if a recovery point is encrypted. The rule is NON_COMPLIANT \
                      if the recovery point is not encrypted.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("BACKUP_RECOVERY_POINT_ENCRYPTED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // AWS Backup.
        designators: &["CONFIG.BACKUP.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        // The catalog publishes no governed resource type for this control.
        governed_resources: NO_GOVERNED_RESOURCES,
        governed_providers: AWS,
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "secretsmanager-using-cmk",
        // The implementing rule's own published text, which states the criterion against the
        // customer master key (CMK) the secret has to be encrypted with and names the
        // default AWS KMS key as the non-compliant case.
        name: "Checks if all secrets in AWS Secrets Manager are encrypted using an AWS Key \
               Management Service (AWS KMS) customer master key (CMK)",
        description: "Checks if all secrets in AWS Secrets Manager are encrypted using an \
                      AWS Key Management Service (AWS KMS) customer master key (CMK). This \
                      rule is NON_COMPLIANT if a secret is encrypted using the default AWS \
                      KMS key",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("SECRETSMANAGER_USING_CMK"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // Secrets Manager, beside `CONFIG.SECRETSMANAGER.DT.5`.
        designators: &["CONFIG.SECRETSMANAGER.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::SecretsManager::Secret"],
        governed_providers: AWS,
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "kms-cmk-not-scheduled-for-deletion",
        // The implementing rule's own published text, which names the service in full where
        // it introduces the abbreviation and by the abbreviation where it names the service
        // the key lives in.
        name: "Checks if AWS Key Management Service (AWS KMS) keys are not scheduled for \
               deletion in AWS KMS",
        description: "Checks if AWS Key Management Service (AWS KMS) keys are not scheduled \
                      for deletion in AWS KMS. The rule is NON_COMPLIANT if KMS keys are \
                      scheduled for deletion.",
        behavior: DETECTIVE,
        severity: CRITICAL,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("KMS_CMK_NOT_SCHEDULED_FOR_DELETION"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // AWS Key Management Service.
        designators: &["CONFIG.KMS.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::KMS::Key"],
        governed_providers: AWS,
        // A key scheduled for deletion takes the data it encrypts with it, so the control
        // governs the same objective as the controls over encryption at rest.
        implements: "encrypt-data-at-rest-in-storage-services",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- encryption in transit ----------------------------------------------
    ControlSeed {
        slug: "alb-http-to-https-redirection-check",
        // The implementing rule's own published text, which opens with the clause the rule
        // was published with rather than the one the current documentation prose uses, and
        // names the load balancer without an article in its compliance criterion.
        name: "Checks whether HTTP to HTTPS redirection is configured on all HTTP \
               listeners of Application Load Balancers",
        description: "Checks whether HTTP to HTTPS redirection is configured on all HTTP \
                      listeners of Application Load Balancers. The rule is NON_COMPLIANT \
                      if one or more HTTP listeners of Application Load Balancer do not \
                      have HTTP to HTTPS redirection configured.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_HTTP_TO_HTTPS_REDIRECTION_CHECK"),
        control_tower_identifier: None,
        // The catalog publishes this control as the eighth of its detective controls over
        // Elastic Load Balancing.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.8"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "cloudfront-viewer-policy-https",
        name: "Checks if your Amazon CloudFront distributions use HTTPS (directly or via a \
               redirection)",
        // The criterion names the distribution configuration's cache-behaviour fields as
        // the published text spells them, `DefaultCacheBehavior` and `CacheBehaviors`.
        description: "Checks if your Amazon CloudFront distributions use HTTPS (directly \
                      or via a redirection). The rule is NON_COMPLIANT if the value of \
                      ViewerProtocolPolicy is set to 'allow-all' for the \
                      DefaultCacheBehavior or for the CacheBehaviors.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CLOUDFRONT_VIEWER_POLICY_HTTPS"),
        control_tower_identifier: None,
        // The catalog publishes this control as the tenth of its detective controls over
        // Amazon CloudFront.
        designators: &["CONFIG.CLOUDFRONT.DT.10"],
        // A distribution is a global resource, so the control is effective in every
        // Region and reports no deployable Region of its own.
        scope: GLOBAL,
        deployable_regions: NO_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::CloudFront::Distribution"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "api-gw-ssl-enabled",
        name: "Checks if a REST API stage uses an SSL certificate",
        description: "Checks if a REST API stage uses an SSL certificate. The rule is \
                      NON_COMPLIANT if the REST API stage does not have an associated \
                      SSL certificate.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("API_GW_SSL_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fourth of its detective controls over
        // Amazon API Gateway.
        designators: &["CONFIG.APIGATEWAY.DT.4"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ApiGateway::Stage"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "opensearch-node-to-node-encryption-check",
        // The published text opens with `Check that` rather than `Checks if`, and its
        // criterion ends without a full stop.
        name: "Check that Amazon OpenSearch Service nodes are encrypted end to end",
        description: "Check that Amazon OpenSearch Service nodes are encrypted end to end. \
                      The rule is NON_COMPLIANT if the node-to-node encryption is not \
                      enabled on the domain",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("OPENSEARCH_NODE_TO_NODE_ENCRYPTION_CHECK"),
        control_tower_identifier: None,
        // The catalog publishes this control as the thirteenth of its detective controls
        // over Amazon OpenSearch Service.
        designators: &["CONFIG.OPENSEARCH.DT.13"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::OpenSearchService::Domain"],
        governed_providers: AWS,
        implements: "enforce-encryption-in-transit",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- public and network exposure ---------------------------------------
    ControlSeed {
        slug: "s3-bucket-acl-prohibited",
        // The implementing rule's own published text, which capitalises the resource the
        // way the rule's own title does and states its criterion over buckets in general.
        name: "Checks if Amazon Simple Storage Service (Amazon S3) Buckets allow user \
               permissions through access control lists (ACLs)",
        description: "Checks if Amazon Simple Storage Service (Amazon S3) Buckets allow \
                      user permissions through access control lists (ACLs). The rule is \
                      NON_COMPLIANT if ACLs are configured for user access in Amazon S3 \
                      Buckets.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("S3_BUCKET_ACL_PROHIBITED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the sixteenth of its detective controls
        // over Amazon S3.
        designators: &["CONFIG.S3.DT.16"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::S3::Bucket"],
        governed_providers: AWS,
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "subnet-auto-assign-public-ip-disabled",
        // Control Tower publishes this control, so the catalog publishes Control Tower's
        // own control name and description for it, which state the condition the control
        // detects and both the compliant and the non-compliant outcome, the description
        // naming the governed service in full where it introduces the abbreviation.
        name: "Detect whether any Amazon VPC subnets are assigned a public IP address",
        description: "Detects whether Amazon Virtual Private Cloud (Amazon VPC) subnets are \
                      assigned a public IP address. The rule is COMPLIANT if Amazon VPC \
                      does not have subnets that are assigned a public IP address. The rule \
                      is NON_COMPLIANT if Amazon VPC has subnets that are assigned a public \
                      IP address.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED"),
        control_tower_identifier: Some("AWS-GR_SUBNET_AUTO_ASSIGN_PUBLIC_IP_DISABLED"),
        designators: NO_DESIGNATORS,
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EC2::Subnet"],
        governed_providers: AWS,
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "internet-gateway-authorized-vpc-only",
        name: "Checks if internet gateways are attached to an authorized virtual private \
               cloud (Amazon VPC)",
        // The implementing rule's own published text, whose criterion names the rule
        // parameter listing the gateways' authorized virtual private clouds.
        description: "Checks if internet gateways are attached to an authorized virtual \
                      private cloud (Amazon VPC). The rule is NON_COMPLIANT if internet \
                      gateways are attached to a VPC not listed in AuthorizedVpcIds.",
        behavior: DETECTIVE,
        severity: HIGH,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("INTERNET_GATEWAY_AUTHORIZED_VPC_ONLY"),
        control_tower_identifier: None,
        // The catalog publishes this control as the seventeenth of its detective controls
        // over Amazon EC2.
        designators: &["CONFIG.EC2.DT.17"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EC2::InternetGateway"],
        governed_providers: AWS,
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "cloudfront-default-root-object-configured",
        name: "Checks if an Amazon CloudFront distribution is configured to return a \
               specific object that is the default root object",
        description: "Checks if an Amazon CloudFront distribution is configured to return \
                      a specific object that is the default root object. The rule is \
                      NON_COMPLIANT if Amazon CloudFront distribution does not have a \
                      default root object configured.",
        behavior: DETECTIVE,
        severity: HIGH,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CLOUDFRONT_DEFAULT_ROOT_OBJECT_CONFIGURED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the second of its detective controls over
        // Amazon CloudFront.
        designators: &["CONFIG.CLOUDFRONT.DT.2"],
        scope: GLOBAL,
        deployable_regions: NO_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::CloudFront::Distribution"],
        governed_providers: AWS,
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "lambda-inside-vpc",
        name: "Checks if a Lambda function is allowed access to a virtual private \
               cloud (VPC)",
        description: "Checks if a Lambda function is allowed access to a virtual \
                      private cloud (VPC). The rule is NON_COMPLIANT if the Lambda \
                      function is not VPC enabled.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("LAMBDA_INSIDE_VPC"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fourth of its detective controls over
        // AWS Lambda.
        designators: &["CONFIG.LAMBDA.DT.4"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::Lambda::Function"],
        governed_providers: AWS,
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "opensearch-in-vpc-only",
        name: "Checks if Amazon OpenSearch Service domains are in an Amazon Virtual \
               Private Cloud (VPC)",
        description: "Checks if Amazon OpenSearch Service domains are in an Amazon \
                      Virtual Private Cloud (VPC). The rule is NON_COMPLIANT if an \
                      OpenSearch Service domain endpoint is public.",
        behavior: DETECTIVE,
        severity: CRITICAL,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("OPENSEARCH_IN_VPC_ONLY"),
        control_tower_identifier: None,
        // The catalog publishes this control as the eleventh of its detective controls over
        // Amazon OpenSearch Service.
        designators: &["CONFIG.OPENSEARCH.DT.11"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::OpenSearchService::Domain"],
        governed_providers: AWS,
        implements: "restrict-public-access",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- logging and log protection ----------------------------------------
    ControlSeed {
        slug: "rds-logging-enabled",
        name: "Checks if respective logs of Amazon Relational Database Service (Amazon \
               RDS) are enabled",
        description: "Checks if respective logs of Amazon Relational Database Service \
                      (Amazon RDS) are enabled. The rule is NON_COMPLIANT if any log \
                      types are not enabled.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("RDS_LOGGING_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the twenty-seventh of its detective
        // controls over Amazon RDS.
        designators: &["CONFIG.RDS.DT.27"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::RDS::DBInstance"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "cloudfront-accesslogs-enabled",
        name: "Checks if Amazon CloudFront distributions are configured to deliver access \
               logs to an Amazon S3 bucket using standard logging (legacy)",
        description: "Checks if Amazon CloudFront distributions are configured to deliver \
                      access logs to an Amazon S3 bucket using standard logging (legacy). \
                      The rule is NON_COMPLIANT if a CloudFront distribution does not have \
                      legacy logging configured.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CLOUDFRONT_ACCESSLOGS_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the thirteenth of its detective controls
        // over Amazon CloudFront.
        designators: &["CONFIG.CLOUDFRONT.DT.13"],
        scope: GLOBAL,
        deployable_regions: NO_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::CloudFront::Distribution"],
        governed_providers: AWS,
        implements: "enable-centralized-logging",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "cloud-trail-encryption-enabled",
        // The published text expands the key service as `(AWS KMS)` and states the
        // criterion the COMPLIANT way round, not as its negation.
        name: "Checks if AWS CloudTrail is configured to use the server side encryption \
               (SSE) AWS Key Management Service (AWS KMS) encryption",
        description: "Checks if AWS CloudTrail is configured to use the server side \
                      encryption (SSE) AWS Key Management Service (AWS KMS) encryption. \
                      The rule is COMPLIANT if the KmsKeyId is defined.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CLOUD_TRAIL_ENCRYPTION_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the seventh of its detective controls over
        // AWS CloudTrail.
        designators: &["CONFIG.CLOUDTRAIL.DT.7"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::CloudTrail::Trail"],
        governed_providers: AWS,
        implements: "log-integrity-protection",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "cw-loggroup-retention-period-check",
        name: "Checks if an Amazon CloudWatch LogGroup retention period is set to greater \
               than 365 days or else a specified retention period",
        description: "Checks if an Amazon CloudWatch LogGroup retention period is set to \
                      greater than 365 days or else a specified retention period. The rule \
                      is NON_COMPLIANT if the retention period is less than \
                      MinRetentionTime, if specified, or else 365 days.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("CW_LOGGROUP_RETENTION_PERIOD_CHECK"),
        control_tower_identifier: None,
        // The catalog publishes this control as the second of its detective controls over
        // Amazon CloudWatch Logs.
        designators: &["CONFIG.LOGS.DT.2"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::Logs::LogGroup"],
        governed_providers: AWS,
        implements: "log-retention-enforcement",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- inventory and availability of governed resources -------------------
    ControlSeed {
        slug: "amplify-app-branch-auto-deletion-enabled",
        name: "Checks if AWS Amplify apps automatically disconnect a branch in Amplify \
               Hosting when you delete a branch from your Git repository",
        description: "Checks if AWS Amplify apps automatically disconnect a branch in \
                      Amplify Hosting when you delete a branch from your Git repository. \
                      The rule is NON_COMPLIANT if \
                      configuration.EnableBranchAutoDeletion is false.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("AMPLIFY_APP_BRANCH_AUTO_DELETION_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the third of its detective controls over
        // AWS Amplify.
        designators: &["CONFIG.AMPLIFY.DT.3"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::Amplify::App"],
        governed_providers: AWS,
        // Disconnecting a branch the Git repository no longer has is what keeps the
        // branches an app hosts in step with the ones that exist, which is the common
        // control every other control over automated discovery and tracking of the
        // resources an account holds implements.
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "ec2-instance-managed-by-ssm",
        name: "Checks if your Amazon EC2 instances are managed by AWS Systems Manager \
               (SSM Agent)",
        description: "Checks if your Amazon EC2 instances are managed by AWS Systems \
                      Manager (SSM Agent). The rule is NON_COMPLIANT if the EC2 instance \
                      previously associated with an SSM Agent instance inventory becomes \
                      unreachable or is not managed by SSM Agent.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EC2_INSTANCE_MANAGED_BY_SSM"),
        control_tower_identifier: None,
        // The catalog publishes this control as the twenty-fifth of its detective controls
        // over Amazon EC2.
        designators: &["CONFIG.EC2.DT.25"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EC2::Instance"],
        governed_providers: AWS,
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "ec2-security-group-attached-to-eni",
        // The published text spells the interface in lower case and introduces no
        // abbreviation for it.
        name: "Checks if non-default security groups are attached to elastic network \
               interfaces",
        description: "Checks if non-default security groups are attached to elastic \
                      network interfaces. The rule is NON_COMPLIANT if the security group \
                      is not associated with a network interface.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EC2_SECURITY_GROUP_ATTACHED_TO_ENI"),
        control_tower_identifier: None,
        // The catalog publishes this control as the eleventh of its detective controls over
        // Amazon EC2.
        designators: &["CONFIG.EC2.DT.11"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EC2::SecurityGroup"],
        governed_providers: AWS,
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "eip-attached",
        name: "Checks if all Elastic IP addresses that are allocated to an AWS account are \
               attached to EC2 instances or in-use elastic network interfaces",
        description: "Checks if all Elastic IP addresses that are allocated to an AWS \
                      account are attached to EC2 instances or in-use elastic network \
                      interfaces. The rule is NON_COMPLIANT if the 'AssociationId' is \
                      null for the Elastic IP address.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("EIP_ATTACHED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the eighteenth of its detective controls
        // over Amazon EC2.
        designators: &["CONFIG.EC2.DT.18"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::EC2::EIP"],
        governed_providers: AWS,
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "rds-multi-az-support",
        // The implementing rule's own published text, which states what the rule checks
        // and adds no compliance clause of its own.
        name: "Checks whether high availability is enabled for your RDS DB instances",
        description: "Checks whether high availability is enabled for your RDS DB \
                      instances.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("RDS_MULTI_AZ_SUPPORT"),
        control_tower_identifier: None,
        // The catalog publishes this control as the thirty-third of its detective controls
        // over Amazon RDS.
        designators: &["CONFIG.RDS.DT.33"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::RDS::DBInstance"],
        governed_providers: AWS,
        implements: "asset-performance-management",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- identities, credentials and threat detection -----------------------
    ControlSeed {
        slug: "iam-user-no-policies-check",
        name: "Checks if none of your AWS Identity and Access Management (IAM) users have \
               policies attached",
        description: "Checks if none of your AWS Identity and Access Management (IAM) \
                      users have policies attached. IAM users must inherit permissions \
                      from IAM groups or roles. The rule is NON_COMPLIANT if there is at \
                      least one policy that is attached to the IAM user.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("IAM_USER_NO_POLICIES_CHECK"),
        control_tower_identifier: None,
        // The catalog publishes this control as the eleventh of its detective controls over
        // AWS Identity and Access Management.
        designators: &["CONFIG.IAM.DT.11"],
        // IAM is a global service, so the control is effective in every Region.
        scope: GLOBAL,
        deployable_regions: NO_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::IAM::User"],
        governed_providers: AWS,
        implements: "privileged-access-approval",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "secretsmanager-secret-unused",
        // The implementing rule's own published text, which states the window the rule
        // judges a secret's last access against.
        name: "Checks if AWS Secrets Manager secrets have been accessed in the past 90 days",
        description: "Checks if AWS Secrets Manager secrets have been accessed in the past \
                      90 days. This rule is NON_COMPLIANT if a secret has not been accessed \
                      in 90 days.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("SECRETSMANAGER_SECRET_UNUSED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the third of its detective controls over
        // Secrets Manager.
        designators: &["CONFIG.SECRETSMANAGER.DT.3"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::SecretsManager::Secret"],
        governed_providers: AWS,
        implements: "key-rotation",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "alb-waf-enabled",
        name: "Checks if AWS WAF is enabled on Application Load Balancers (ALBs)",
        description: "Checks if AWS WAF is enabled on Application Load Balancers (ALBs). \
                      The rule is NON_COMPLIANT if key: waf.enabled is set to false.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_WAF_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // Elastic Load Balancing.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        governed_providers: AWS,
        implements: "intrusion-detection-deployment",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "alb-http-drop-invalid-header-enabled",
        // The implementing rule's own published text, kept as the rule publishes it —
        // including the "Checks if rule evaluates" opening the rule was published with —
        // and followed by the rule's own compliance criterion, which names the load
        // balancer attribute the rule reads.
        name: "Checks if rule evaluates AWS Application Load Balancers (ALB) to ensure \
               they are configured to drop http headers",
        description: "Checks if rule evaluates AWS Application Load Balancers (ALB) to \
                      ensure they are configured to drop http headers. The rule is \
                      NON_COMPLIANT if the value of \
                      routing.http.drop_invalid_header_fields.enabled is set to false.",
        behavior: DETECTIVE,
        severity: MEDIUM,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("ALB_HTTP_DROP_INVALID_HEADER_ENABLED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the fifth of its detective controls over
        // Elastic Load Balancing, beside `CONFIG.ELASTICLOADBALANCING.DT.1` over the web
        // ACL on a load balancer and `CONFIG.ELASTICLOADBALANCING.DT.8` over its HTTP
        // listeners.
        designators: &["CONFIG.ELASTICLOADBALANCING.DT.5"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::ElasticLoadBalancingV2::LoadBalancer"],
        governed_providers: AWS,
        // Dropping a malformed HTTP header at the load balancer stops a request the
        // application behind it would otherwise have to interpret, which is the objective
        // the catalog's other control over how a load balancer handles the requests
        // reaching it implements as well.
        implements: "intrusion-detection-deployment",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    // --- the build and deployment configuration of a hosted application ------
    ControlSeed {
        slug: "amplify-app-build-spec-configured",
        name: "Checks if AWS Amplify apps have a build specification configured",
        description: "Checks if AWS Amplify apps have a build specification configured. \
                      The rule is NON_COMPLIANT if configuration.BuildSpec does not \
                      exist.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("AMPLIFY_APP_BUILD_SPEC_CONFIGURED"),
        control_tower_identifier: None,
        // The catalog publishes this control as the eighth of its detective controls over
        // AWS Amplify, beside `CONFIG.AMPLIFY.DT.3` over the branch a deleted Git branch
        // leaves behind.
        designators: &["CONFIG.AMPLIFY.DT.8"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::Amplify::App"],
        governed_providers: AWS,
        // A build specification is the record of how the app is built and deployed, so the
        // control over an app that has one implements the common control every other
        // control over the recorded, discoverable configuration of the software an account
        // runs implements — the same one the catalog's other control over an Amplify app
        // implements.
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
    ControlSeed {
        slug: "amplify-app-description",
        name: "Checks if AWS Amplify apps have a description",
        description: "Checks if AWS Amplify apps have a description. The rule is \
                      NON_COMPLIANT if configuration.Description does not exist or is an \
                      empty string.",
        behavior: DETECTIVE,
        severity: LOW,
        implementation_type: CONFIG_RULE,
        implementation_identifier: Some("AMPLIFY_APP_DESCRIPTION"),
        control_tower_identifier: None,
        // The catalog publishes this control as the first of its detective controls over
        // AWS Amplify, beside `CONFIG.AMPLIFY.DT.3` over the branch a deleted Git branch
        // leaves behind and `CONFIG.AMPLIFY.DT.8` over the app's build specification.
        designators: &["CONFIG.AMPLIFY.DT.1"],
        scope: REGIONAL,
        deployable_regions: GENERALLY_AVAILABLE_REGIONS,
        parameters: NO_PARAMETERS,
        governed_resources: &["AWS::Amplify::App"],
        governed_providers: AWS,
        // A description is what the inventory record of the app says the app is for, so
        // this control implements the same common control as the catalog's other controls
        // over the recorded, discoverable configuration of the software an account runs.
        // Like every other row's, this is this table's own cross-walk for the control's
        // subject rather than a mapping a recorded response states.
        implements: "maintain-an-asset-inventory",
        frameworks: NO_FRAMEWORK_ITEMS,
    },
];

/// The published catalog record of every control in this file that this catalog records
/// one for, read together with [`super::PUBLISHED_CATALOG_RECORDS`].
///
/// Source and rule are the parent table's: the opaque identifier the control's published
/// ARN carries and the instant the catalog publishes as its release time are the
/// catalog's own published facts, derivable from neither the request nor the row, and one
/// identifier names the control for every caller, in every partition and on every run. A
/// row this table does not name is served under an identifier minted from its slug.
pub(super) const PUBLISHED_CONFIG_RULE_CATALOG_RECORDS: &[PublishedCatalogRecord] = &[
    PublishedCatalogRecord {
        slug: "amplify-app-branch-auto-deletion-enabled",
        identifier: "euxuvowxng7e4is06zzg6avbj",
        release_time: Some(1_735_516_800),
    },
    PublishedCatalogRecord {
        slug: "acm-certificate-transparent-logging-enabled",
        identifier: "807si05f8op37hy9qnk5nzylq",
        release_time: Some(1_779_840_000),
    },
    PublishedCatalogRecord {
        slug: "api-gw-cache-enabled-and-encrypted",
        identifier: "8yfgv1as4flg600mdijhjyq69",
        release_time: Some(1_575_936_000),
    },
    PublishedCatalogRecord {
        slug: "alb-http-to-https-redirection-check",
        identifier: "al4qqb9eufjozqgn8bbxxwg1p",
        release_time: Some(1_559_520_000),
    },
    PublishedCatalogRecord {
        slug: "cloudfront-viewer-policy-https",
        identifier: "9g7y84m2v4q22ws0op5jqspup",
        release_time: Some(1_563_408_000),
    },
    // Released with the control over Application Load Balancer certificates from ACM,
    // which carries the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "api-gw-ssl-enabled",
        identifier: "elhhqhejew66ubuqpf8ankj1n",
        release_time: Some(1_594_771_200),
    },
    // Released together with the controls over CloudWatch log-group retention and
    // Application Load Balancer web ACLs below.
    PublishedCatalogRecord {
        slug: "cloudfront-default-root-object-configured",
        identifier: "jl8cyw64jfpl9cal11yzd2j7",
        release_time: Some(1_594_166_400),
    },
    PublishedCatalogRecord {
        slug: "cloudfront-accesslogs-enabled",
        identifier: "e7iqv7b0qx6hcpw912qqrmadf",
        release_time: Some(1_592_179_200),
    },
    PublishedCatalogRecord {
        slug: "cw-loggroup-retention-period-check",
        identifier: "br8f3rbgtez3tn85jjem3nom",
        release_time: Some(1_594_166_400),
    },
    PublishedCatalogRecord {
        slug: "ec2-instance-managed-by-ssm",
        identifier: "4umpryrg5l61yhv1ixcdou0ma",
        release_time: Some(1_534_809_600),
    },
    PublishedCatalogRecord {
        slug: "eip-attached",
        identifier: "91sn66egshnk7jeyn0k6p5z8q",
        release_time: Some(1_451_606_400),
    },
    PublishedCatalogRecord {
        slug: "alb-waf-enabled",
        identifier: "cbjkljv39xm9pnuitpntsm4xd",
        release_time: Some(1_594_166_400),
    },
    // The opaque identifier the catalog publishes this control's ARN under, and the
    // instant it dates the control's release at — the same instant it dates the control
    // over the web ACL on a load balancer and the one over Classic Load Balancer listeners
    // with (see `super::PUBLISHED_CATALOG_RECORDS`): one release, one instant.
    PublishedCatalogRecord {
        slug: "alb-http-drop-invalid-header-enabled",
        identifier: "3zmcr7k70jd9p67y5h1gksa26",
        release_time: Some(1_594_166_400),
    },
    // Released together with the control over API Gateway stage SSL certificates above,
    // which carries the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "secretsmanager-using-cmk",
        identifier: "cvyb00yl82opa9octif63s9b1",
        release_time: Some(1_594_771_200),
    },
    PublishedCatalogRecord {
        slug: "internet-gateway-authorized-vpc-only",
        identifier: "1d908j9c0qtyr5vq7mora1ht2",
        release_time: Some(1_558_310_400),
    },
    PublishedCatalogRecord {
        slug: "kms-cmk-not-scheduled-for-deletion",
        identifier: "4kbh6euysu0ufxhdzh76kq6rd",
        release_time: Some(1_559_174_400),
    },
    PublishedCatalogRecord {
        slug: "backup-recovery-point-encrypted",
        identifier: "f2z4q47tqvr1h0ovoy5klwp7o",
        release_time: Some(1_626_998_400),
    },
    PublishedCatalogRecord {
        slug: "cloud-trail-encryption-enabled",
        identifier: "b5uo2i5cg3b32u00h3fx6fbrt",
        release_time: Some(1_535_500_800),
    },
    PublishedCatalogRecord {
        slug: "ec2-ebs-encryption-by-default",
        identifier: "do2podvuuqioqdro24fny7tbf",
        release_time: Some(1_590_364_800),
    },
    // Released with the control over HTTPS viewer policies on CloudFront distributions
    // above, which carries the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "ec2-security-group-attached-to-eni",
        identifier: "96ojkxif5ixxv48cgnmbd6486",
        release_time: Some(1_563_408_000),
    },
    PublishedCatalogRecord {
        slug: "iam-user-no-policies-check",
        identifier: "edlyctp7fji2loww5ndk0ym5w",
        release_time: Some(1_479_772_800),
    },
    // Released with the control over internet gateways on authorized VPCs above, which
    // carries the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "lambda-inside-vpc",
        identifier: "jy5yd51dcuq7lndh6tzq1odh",
        release_time: Some(1_558_310_400),
    },
    PublishedCatalogRecord {
        slug: "opensearch-in-vpc-only",
        identifier: "eii6ethb01dgch5ruy0ycag5g",
        release_time: Some(1_636_416_000),
    },
    // Released with the control over bucket access control lists below, which carries the
    // same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "opensearch-node-to-node-encryption-check",
        identifier: "6zhndmw4dunmhrc0kgb7hbs4q",
        release_time: Some(1_637_193_600),
    },
    PublishedCatalogRecord {
        slug: "sagemaker-endpoint-configuration-kms-key-configured",
        identifier: "i4cdcl01auws2k0z9x9nt0ka",
        release_time: Some(1_575_936_000),
    },
    // Released with the controls over CloudWatch log-group retention, CloudFront default
    // root objects and Application Load Balancer web ACLs above, which carry the same
    // instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "rds-logging-enabled",
        identifier: "3a7k1z5o943itc77t9ekmnykr",
        release_time: Some(1_594_166_400),
    },
    PublishedCatalogRecord {
        slug: "rds-multi-az-support",
        identifier: "uoq8qmmfrrflt27ud1nb5cc7",
        release_time: Some(1_474_416_000),
    },
    PublishedCatalogRecord {
        slug: "s3-bucket-acl-prohibited",
        identifier: "b8a1se57djwbr7y1vmk45gs4e",
        release_time: Some(1_637_193_600),
    },
    // Released with the control over certificate transparency logging above, which carries
    // the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "secretsmanager-secret-unused",
        identifier: "cyhjhc3mpovjzguuvlzsneso3",
        release_time: Some(1_779_840_000),
    },
    PublishedCatalogRecord {
        slug: "subnet-auto-assign-public-ip-disabled",
        identifier: "50z1ot237wl8u1lv5ufau6qqo",
        release_time: Some(1_638_230_400),
    },
    // Released with the controls over certificate transparency logging and over an
    // unused secret above, which carry the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "amplify-app-build-spec-configured",
        identifier: "brk4o5s7o1kzh5lagir4189ov",
        release_time: Some(1_779_840_000),
    },
    // Released with the control over the branch a deleted Git branch leaves behind above,
    // which carries the same instant: one release, one instant.
    PublishedCatalogRecord {
        slug: "amplify-app-description",
        identifier: "pl1lpcd204c8np1bsci4l62w",
        release_time: Some(1_735_516_800),
    },
];
