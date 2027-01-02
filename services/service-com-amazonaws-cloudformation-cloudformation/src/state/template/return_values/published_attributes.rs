// SPDX-License-Identifier: CC0-1.0

//! The NAMES of the `Fn::GetAtt` attributes each resource type publishes: one concern of
//! [`super`], carried here so that table and the per-resource values beside it each stay inside
//! the line bound this project holds a file to.

use super::*;

/// The NAMES of the `Fn::GetAtt` attributes a resource of this type publishes — the other
/// half of the catalogue [`return_values`] above keys, read without a resource.
///
/// Source: the very same per-type "Return values" sections. Which attributes a type
/// publishes is a property of the TYPE, while the values [`return_values`] computes are
/// properties of one provisioned resource, so the extension registry can report what a
/// published resource type's schema DEFINES
/// ([`crate::state::resource_schema`](crate::state::resource_schema)) with no stack having
/// declared one. A type this emulator carries no return values for publishes no
/// attributes, and gets the empty list.
///
/// This is the same split [`declared_name_property`] is in: an arm added to
/// [`return_values`] has to be added here too, which
/// `published_attribute_names_are_the_catalogued_return_values` in this module's tests
/// enforces — it compares this list, type by type, against the attributes the arm actually
/// inserts. The order is the sorted order a resource's own attribute map holds them in, so
/// a document built from them is byte-for-byte the same on every read.
pub fn published_attribute_names(resource_type: &str) -> &'static [&'static str] {
    // Each of the four Amazon Transcribe CUSTOM-INPUT types publishes the ARN its `Ref`
    // returns — the handle that service's own tagging calls take for one of these resources —
    // with the read-only values its own read reports beside it. The ARN is built from the name
    // the declaration states rather than minted by Amazon Transcribe, so the naming rules
    // compute it from the declaration itself. Resolved ahead of the table, so the type is read
    // once and a type that is not one of this family's falls through to it.
    if let Some(names) =
        crate::state::provisioner::transcribe_resources::transcribe_attribute_names(resource_type)
    {
        return names;
    }
    // Amazon Translate's two types each publish the languages that service read off the file
    // the resource was imported from, with the import's own status beside them for a parallel
    // data resource and the file's format for a custom terminology. Each type's `Ref` returns
    // the resource's ARN rather than a name, so the ARN is the physical id rather than an
    // attribute. Resolved ahead of the table for the reason the family above it is.
    if let Some(names) =
        crate::state::provisioner::translate_resources::translate_attribute_names(resource_type)
    {
        return names;
    }
    // Each of the four AWS Global Accelerator types publishes the ARN that service mints for
    // the resource, with an accelerator publishing the DNS name it announces and the second one
    // a dual-stack accelerator also has beside it. Resolved ahead of the table for the reason
    // the two families above it are.
    if let Some(names) =
        crate::state::provisioner::global_accelerator::attribute_names(resource_type)
    {
        return names;
    }
    // Resource Explorer's three types: the Region's index publishes the ARN that service minted
    // — which is this resource's physical id — and the state it reports the index in, a view
    // publishes the `ViewArn` that service minted, and a default-view association the principal
    // the view is the default for. Resolved ahead of the table for the reason the families above
    // it are.
    if let Some(names) =
        crate::state::provisioner::resource_explorer::resource_explorer_attribute_names(
            resource_type,
        )
    {
        return names;
    }
    // AWS License Manager's three types: each publishes the ARN that service minted for the
    // resource — which is this resource's physical id — with the version it holds the record at
    // beside it for the two VERSIONED records, a license and a grant. Resolved ahead of the
    // table for the reason the families above it are.
    if let Some(names) =
        crate::state::provisioner::license_manager::license_manager_attribute_names(resource_type)
    {
        return names;
    }
    // API Portal's four types: the product, one page of it and the portal each publish the ARN
    // that service minted for the resource — which is this resource's physical id — and the id
    // inside it, while a sharing policy publishes the product it is on, which is its whole
    // identity. Resolved ahead of the table for the reason the families above it are.
    if let Some(names) =
        crate::state::provisioner::apiportal_resources::apiportal_attribute_names(resource_type)
    {
        return names;
    }
    match resource_type {
        // AWS IoT's STREAM: the ARN its `Ref` returns — the handle an `iot:DescribeStream`
        // policy statement names one by — and the id that ARN carries.
        crate::state::provisioning::iot_ota_resources::IOT_STREAM => {
            crate::state::provisioning::iot_ota_resources::STREAM_ATTRIBUTE_NAMES
        }
        // Amazon Comprehend's custom document classifier publishes the ARN its `Ref` returns —
        // the handle every call of that service on the trained model takes — and nothing else.
        crate::state::provisioner::comprehend_document_classifier::COMPREHEND_DOCUMENT_CLASSIFIER => {
            crate::state::provisioner::comprehend_document_classifier::DOCUMENT_CLASSIFIER_ATTRIBUTES
        }
        // The newer Lake Formation permission type publishes the two halves of its composite
        // primary identifier, and nothing else: the principal the grant was made to and the
        // Data Catalog resource it is on.
        LAKEFORMATION_PRINCIPAL_PERMISSIONS => &[
            lake_formation_permissions::PRINCIPAL_IDENTIFIER_PROPERTY,
            lake_formation_permissions::RESOURCE_IDENTIFIER_PROPERTY,
        ],
        ACMPCA_CERTIFICATE_AUTHORITY => &["Arn", "CertificateSigningRequest"],
        // The three Amazon Lex V2 types, each publishing the values that service's own create
        // answers for one: the bot's ARN and the `botId` inside it, the numeric version it
        // assigned when it cut a version, and an alias's ARN, its own id and the status it is
        // in ([`crate::state::provisioner::lex_bots`]).
        lex_bots::LEX_BOT => lex_bots::LEX_BOT_ATTRIBUTES,
        lex_bots::LEX_BOT_VERSION => lex_bots::LEX_BOT_VERSION_ATTRIBUTES,
        lex_bots::LEX_BOT_ALIAS => lex_bots::LEX_BOT_ALIAS_ATTRIBUTES,
        // The resource-based POLICY attached to one of those bots or aliases, publishing the
        // two read-only values its schema declares: the policy's own identity and the revision
        // that service holds the document at.
        lex_bots::LEX_RESOURCE_POLICY => lex_bots::LEX_RESOURCE_POLICY_ATTRIBUTES,
        ACMPCA_CERTIFICATE => &["Arn", "Certificate"],
        ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION => &["CompleteCertificateChain"],
        // The access an ACM for Nitro Enclaves application's role is given to a certificate
        // publishes the three facts of the bundle that access uploads: the Amazon S3 bucket it
        // was uploaded to, the object key inside it and the KMS key its private key is
        // encrypted with.
        crate::state::provisioner::enclave_certificate_associations::EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION => {
            crate::state::provisioner::enclave_certificate_associations::ENCLAVE_CERTIFICATE_ASSOCIATION_ATTRIBUTES
        }
        BACKUP_VAULT => &["BackupVaultArn", "BackupVaultName"],
        // The other four AWS Backup types, each publishing the read-only values AWS Backup
        // decides for it: an air-gapped vault's ARN, key, state and vault type, and the ARN that
        // service minted for a report plan, a restore testing plan and a tiering configuration.
        // (A restore testing SELECTION publishes none: its schema declares no read-only
        // property.)
        backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT => {
            backup_resources::BACKUP_AIR_GAPPED_VAULT_ATTRIBUTES
        }
        backup_resources::BACKUP_REPORT_PLAN => backup_resources::BACKUP_REPORT_PLAN_ATTRIBUTES,
        backup_resources::BACKUP_RESTORE_TESTING_PLAN => {
            backup_resources::BACKUP_RESTORE_TESTING_PLAN_ATTRIBUTES
        }
        backup_resources::BACKUP_TIERING_CONFIGURATION => {
            backup_resources::BACKUP_TIERING_CONFIGURATION_ATTRIBUTES
        }
        // The LEGAL HOLD publishes the three values AWS Backup decides for it: the identity it
        // minted, the ARN built around it and the state the hold is in.
        crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD => {
            crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD_ATTRIBUTES
        }
        "AWS::SNS::Topic" => &["TopicArn", "TopicName"],
        SQS_QUEUE => &["Arn", "QueueName", "QueueUrl"],
        // Each of the SageMaker AI types publishes the one attribute that carries the
        // resource's own name.
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_MODEL => &["ModelName"],
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT_CONFIG => {
            &["EndpointConfigName"]
        }
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT => &["EndpointName"],
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_NOTEBOOK_INSTANCE => {
            &["NotebookInstanceName"]
        }
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG => {
            &["NotebookInstanceLifecycleConfigName"]
        }
        // The custom IMAGE publishes the ARN of the image instead, which is also what its `Ref`
        // returns.
        crate::state::provisioning::sagemaker_image::SAGEMAKER_IMAGE => {
            &[crate::state::provisioning::sagemaker_image::IMAGE_ARN_ATTRIBUTE]
        }
        // The three Studio types, each publishing the handles its own create answers with: the
        // domain's ARN, the `DomainId` SageMaker minted and its Studio URL, the user profile's
        // ARN, and the space's ARN beside the address that service serves it at.
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN => {
            &["DomainArn", "DomainId", "Url"]
        }
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_USER_PROFILE => {
            &["UserProfileArn"]
        }
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_SPACE => &["SpaceArn", "Url"],
        // Each of the fourteen entities of that control plane publishes the one attribute that
        // carries the resource's own name, beside the ARN its `Ref` returns
        // ([`crate::state::provisioning::sagemaker_ai_entities`]).
        other
            if !crate::state::provisioning::sagemaker_ai_entities::published_attributes_of(other)
                .is_empty() =>
        {
            crate::state::provisioning::sagemaker_ai_entities::published_attributes_of(other)
        }
        "AWS::S3::Bucket" => &[
            "Arn",
            "DomainName",
            "DualStackDomainName",
            "RegionalDomainName",
            "WebsiteURL",
        ],
        S3TABLES_TABLE_BUCKET => &[S3TABLES_TABLE_BUCKET_ARN_ATTRIBUTE],
        // The TABLE in one of those buckets, publishing the three values Amazon S3 Tables
        // reports for it: the ARN it minted, the version token of the table and the warehouse
        // location its files live under.
        S3TABLES_TABLE => &[
            S3TABLES_TABLE_ARN_ATTRIBUTE,
            S3TABLES_TABLE_VERSION_TOKEN_ATTRIBUTE,
            S3TABLES_TABLE_WAREHOUSE_LOCATION_ATTRIBUTE,
        ],
        S3VECTORS_VECTOR_BUCKET => &["VectorBucketArn"],
        S3VECTORS_INDEX => &["IndexArn"],
        // The account's own Amazon SES Virtual Deliverability Manager configuration publishes
        // the single read-only identifier that names it, which is also what its `Ref` returns.
        crate::state::provisioner::ses_v2_resources::SES_VDM_ATTRIBUTES => {
            &[crate::state::provisioner::ses_v2_resources::VDM_ATTRIBUTES_RESOURCE_ID_ATTRIBUTE]
        }
        "AWS::DynamoDB::Table" => &["Arn", "StreamArn"],
        // The same type declared for a group of Regions publishes the table's own `TableId`
        // beside them.
        DYNAMODB_GLOBAL_TABLE => &["Arn", "StreamArn", "TableId"],
        // "Fn::GetAtt … Arn: the ARN of the function" and the two members of the composite
        // `SnapStartResponse` the function reports its SnapStart setting through.
        "AWS::Lambda::Function" => &[
            "Arn",
            "SnapStartResponse.ApplyOn",
            "SnapStartResponse.OptimizationStatus",
        ],
        // "Fn::GetAtt … FunctionArn: the ARN of the version. Version: the version number."
        LAMBDA_VERSION => &["FunctionArn", "Version"],
        // "Fn::GetAtt … AliasArn: the Amazon Resource Name (ARN) of the alias."
        LAMBDA_ALIAS => &["AliasArn"],
        // "Fn::GetAtt … FunctionArn: the Amazon Resource Name (ARN) of the function. FunctionUrl:
        // the HTTP URL endpoint for your function." Both are values AWS Lambda answers for the
        // URL it created ([`crate::state::provisioning::lambda_url`]), and the ARN is also what
        // that type's `Ref` returns.
        crate::state::provisioning::lambda_url::LAMBDA_URL => &["FunctionArn", "FunctionUrl"],
        "AWS::Logs::LogGroup" => &["Arn"],
        TRANSFER_SERVER => &["Arn", "ServerId"],
        // The four Transfer Family types beside it, each publishing the ARN that service
        // built and the identifier it assigned — the same value the type's `Ref` returns.
        // (A connector's documented `ServiceManagedEgressIpAddresses` is LIST-valued, so it
        // is not carried, for the reason the head of [`ref_and_get_att::return_values`]
        // records.)
        crate::state::provisioner::transfer_resources::TRANSFER_CERTIFICATE => {
            TRANSFER_CERTIFICATE_ATTRIBUTES
        }
        crate::state::provisioner::transfer_resources::TRANSFER_PROFILE => {
            TRANSFER_PROFILE_ATTRIBUTES
        }
        crate::state::provisioner::transfer_resources::TRANSFER_WORKFLOW => {
            TRANSFER_WORKFLOW_ATTRIBUTES
        }
        crate::state::provisioner::transfer_resources::TRANSFER_CONNECTOR => {
            TRANSFER_CONNECTOR_ATTRIBUTES
        }
        IAM_ACCESS_KEY => &["SecretAccessKey"],
        "AWS::IAM::Role" => &["Arn"],
        ECR_PUBLIC_REPOSITORY => &["Arn"],
        FIREHOSE_DELIVERY_STREAM => &["Arn"],
        KINESIS_STREAM => &["Arn"],
        // The delivery channel and the registered consumer of that same service, each
        // publishing the values its own ARN is built from.
        KINESIS_CHANNEL => KINESIS_CHANNEL_ATTRIBUTES,
        KINESIS_STREAM_CONSUMER => KINESIS_STREAM_CONSUMER_ATTRIBUTES,
        ECR_REPOSITORY => &["Arn", "RepositoryUri"],
        // The three Amazon EFS types, each publishing the values its own "Return values"
        // section names: the file system's ARN and id, the access point's id and ARN, and the
        // mount target's id and the address Amazon EFS placed it at.
        EFS_FILE_SYSTEM => &[
            efs_resources::ARN_ATTRIBUTE,
            efs_resources::FILE_SYSTEM_ID_ATTRIBUTE,
        ],
        EFS_ACCESS_POINT => &[
            efs_resources::ACCESS_POINT_ID_ATTRIBUTE,
            efs_resources::ARN_ATTRIBUTE,
        ],
        EFS_MOUNT_TARGET => &[
            efs_resources::ID_ATTRIBUTE,
            efs_resources::IP_ADDRESS_ATTRIBUTE,
        ],
        // The four S3 Files types, each publishing the values its own create answers for one,
        // in the sorted order a resource's attribute map holds them in: a file system's ARN,
        // id and status, an access point's ARN, id and status, and a mount target's id and
        // status beside the network placement that service chose. A FILE SYSTEM POLICY
        // publishes none — the file system it is on is its whole identity, which its `Ref`
        // returns.
        S3FILES_FILE_SYSTEM => &[
            s3files_resources::FILE_SYSTEM_ARN_ATTRIBUTE,
            s3files_resources::FILE_SYSTEM_ID_ATTRIBUTE,
            s3files_resources::STATUS_ATTRIBUTE,
        ],
        S3FILES_ACCESS_POINT => &[
            s3files_resources::ACCESS_POINT_ARN_ATTRIBUTE,
            s3files_resources::ACCESS_POINT_ID_ATTRIBUTE,
            s3files_resources::STATUS_ATTRIBUTE,
        ],
        S3FILES_MOUNT_TARGET => &[
            s3files_resources::AVAILABILITY_ZONE_ID_ATTRIBUTE,
            s3files_resources::MOUNT_TARGET_ID_ATTRIBUTE,
            s3files_resources::NETWORK_INTERFACE_ID_ATTRIBUTE,
            s3files_resources::STATUS_ATTRIBUTE,
            s3files_resources::VPC_ID_ATTRIBUTE,
        ],
        ECS_CLUSTER => &["Arn"],
        // A pipeline publishes the ARN CodePipeline keys it by and the VERSION that service
        // allocates for it; a webhook the URL that service generates for it.
        CODEPIPELINE_PIPELINE => &["Arn", "Version"],
        CODEPIPELINE_WEBHOOK => &["Url"],
        EKS_CLUSTER => &[
            "Arn",
            "CertificateAuthorityData",
            "ClusterSecurityGroupId",
            "EncryptionConfigKeyArn",
            "Endpoint",
            "OpenIdConnectIssuerUrl",
        ],
        EKS_POD_IDENTITY_ASSOCIATION => &["AssociationArn", "AssociationId"],
        // An add-on and a node group each publish the ARN Amazon EKS minted for the
        // resource (`Addon$addonArn`, `Nodegroup$nodegroupArn`), which is the one value only
        // that service can produce: it carries an identifier that service draws per
        // resource, so it is read off the resource it created rather than computed here.
        EKS_ADDON | EKS_NODEGROUP => &["Arn"],
        // A capability publishes the ARN Amazon EKS minted for it beside the status it is in
        // and the version of the software that service installed, each of them a value only
        // that service can produce
        // ([`crate::state::provisioner::eks_capabilities`] reads them off the capability).
        crate::state::provisioner::eks_capabilities::EKS_CAPABILITY => {
            &["Arn", "Status", "Version"]
        }
        SSM_ASSOCIATION => &[SSM_ASSOCIATION_ID_ATTRIBUTE],
        // A resource policy publishes the two values Systems Manager computes for it — the id
        // it minted and the hash of the version in force — which are the properties its schema
        // marks read-only.
        crate::state::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY => {
            crate::state::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY_ATTRIBUTES
        }
        // A patch baseline publishes the id Systems Manager minted for it, which is also what
        // its `Ref` returns.
        crate::state::provisioning::ssm_patch_baseline::SSM_PATCH_BASELINE => {
            &[SSM_PATCH_BASELINE_ID_ATTRIBUTE]
        }
        BATCH_COMPUTE_ENVIRONMENT => &["ComputeEnvironmentArn"],
        BATCH_JOB_QUEUE => &["JobQueueArn"],
        BATCH_JOB_DEFINITION => &["JobDefinitionArn"],
        BATCH_SERVICE_ENVIRONMENT => &["ServiceEnvironmentArn"],
        // The two SHARING-plane types: a scheduling policy publishes the ARN AWS Batch mints
        // for it, and a quota share the ARN that service composes under the queue it is on.
        BATCH_SCHEDULING_POLICY => &[crate::state::provisioner::SCHEDULING_POLICY_ARN_ATTRIBUTE],
        BATCH_QUOTA_SHARE => &[crate::state::provisioner::QUOTA_SHARE_ARN_ATTRIBUTE],
        // A consumable resource publishes the ARN AWS Batch holds it under.
        BATCH_CONSUMABLE_RESOURCE => {
            &[crate::state::provisioner::CONSUMABLE_RESOURCE_ARN_ATTRIBUTE]
        }
        ECS_TASK_DEFINITION => &["TaskDefinitionArn"],
        ELB_LOAD_BALANCER => &[
            "CanonicalHostedZoneID",
            "DNSName",
            "LoadBalancerFullName",
            "LoadBalancerName",
            "SecurityGroups",
        ],
        ELB_TARGET_GROUP => &[
            "LoadBalancerArns",
            "TargetGroupArn",
            "TargetGroupFullName",
            "TargetGroupName",
        ],
        // Source: `AWS::ElasticLoadBalancingV2::TrustStore`'s own "Return values" section —
        // the number of CA certificates the bundle it was created from holds, the status
        // Elastic Load Balancing reports the trust store in, and the ARN that service minted
        // for it (which is also what its `Ref` returns).
        ELB_TRUST_STORE => &["NumberOfCaCertificates", "Status", "TrustStoreArn"],
        "AWS::RDS::DBCluster" => &[
            "DBClusterArn",
            "DBClusterResourceId",
            "Endpoint.Address",
            "Endpoint.Port",
            MASTER_USER_SECRET_ARN_ATTRIBUTE,
            "ReadEndpoint.Address",
        ],
        "AWS::RDS::DBInstance" => &[
            "DBInstanceArn",
            "DbiResourceId",
            "Endpoint.Address",
            "Endpoint.Port",
            MASTER_USER_SECRET_ARN_ATTRIBUTE,
        ],
        // Source: `AWS::DocDB::DBCluster`'s and `AWS::DocDB::DBInstance`'s own "Return
        // values" sections — the cluster publishes the resource id that service minted, its
        // two connection endpoints and the port its engine listens on, and a member instance
        // its own endpoint and port. The names are FLAT, where the two Amazon RDS types above
        // publish members of their read-only endpoint structures. Stated beside the arms that
        // fill them ([`crate::state::provisioner::docdb_resources`]).
        crate::state::provisioner::docdb_resources::DOCDB_DB_CLUSTER => {
            crate::state::provisioner::docdb_resources::DOCDB_DB_CLUSTER_ATTRIBUTES
        }
        crate::state::provisioner::docdb_resources::DOCDB_DB_INSTANCE => {
            crate::state::provisioner::docdb_resources::DOCDB_DB_INSTANCE_ATTRIBUTES
        }
        // Source: `AWS::Neptune::DBCluster`'s own "Return values" section — the resource id
        // that service minted, the cluster's two connection endpoints and the port its engine
        // listens on, published FLAT exactly as the Amazon DocumentDB cluster above publishes
        // them — and `AWS::Neptune::DBInstance`'s, where a member instance publishes its own
        // endpoint and the port it accepts connections on. Stated beside the arms that fill
        // them ([`crate::state::provisioner::neptune_relational`]).
        crate::state::provisioner::neptune_relational::NEPTUNE_DB_CLUSTER => {
            crate::state::provisioner::neptune_relational::NEPTUNE_DB_CLUSTER_ATTRIBUTES
        }
        crate::state::provisioner::neptune_relational::NEPTUNE_DB_INSTANCE => {
            crate::state::provisioner::neptune_relational::NEPTUNE_DB_INSTANCE_ATTRIBUTES
        }
        SECRETSMANAGER_SECRET => &["Id"],
        // Source: `AWS::SecretsManager::SecretTargetAttachment`'s own "Return values" section —
        // "Id", which is the ARN of the secret the target was attached to, the same value its
        // `Ref` returns. Publishing it is what lets an output read it: an attribute a type
        // publishes always resolves, where a read of one no resource of the type answers
        // resolves to nothing and leaves the output with no value
        // ([`crate::state::provisioning::secretsmanager_secret_target_attachment`] writes it).
        SECRETSMANAGER_SECRET_TARGET_ATTACHMENT => {
            &[crate::state::provisioning::secretsmanager_secret_target_attachment::ID_ATTRIBUTE]
        }
        EC2_VPC => &["VpcId"],
        EC2_SUBNET => &["SubnetId"],
        EC2_SECURITY_GROUP => &["GroupId"],
        EC2_INTERNET_GATEWAY => &["InternetGatewayId"],
        EC2_ROUTE_TABLE => &["RouteTableId"],
        // Source: `AWS::EC2::Route`'s own "Return values" section — "CidrBlock: the CIDR block
        // used for the destination match", which is the destination the declaration states
        // ([`ec2_route_destination`]). Its `Ref` is the route's own composite id rather than
        // one of these attributes.
        EC2_ROUTE => &["CidrBlock"],
        EC2_EIP => &["AllocationId", "PublicIp"],
        EC2_NAT_GATEWAY => &["NatGatewayId"],
        // Source: `AWS::EC2::FlowLog`'s own "Return values" section — "Id: the Flow Log ID",
        // which is the `fl-…` identifier its `Ref` returns and the one `CreateFlowLogs`
        // answered ([`crate::state::provisioning::ec2_flow_log`]).
        crate::state::provisioning::ec2_flow_log::EC2_FLOW_LOG => {
            &[crate::state::provisioning::ec2_flow_log::ID_ATTRIBUTE]
        }
        EC2_DHCP_OPTIONS => &["DhcpOptionsId"],
        EC2_VPN_GATEWAY => &["VPNGatewayId"],
        EC2_NETWORK_ACL | EC2_NETWORK_INTERFACE | EC2_VPC_ENDPOINT => &["Id"],
        // The two BINDING types whose published return value is the identifier their `Ref`
        // already carries: "Fn::GetAtt Id" of a subnet-route table association is the
        // `rtbassoc-…` id `AssociateRouteTable` answered, and of a VPC gateway attachment the
        // attachment id the kind of gateway and its VPC make up
        // ([`ec2_gateway_attachment_identity`]). Publishing them is what lets an output read
        // one: an attribute a type publishes always resolves, where a read of one no resource
        // of the type answers resolves to nothing and leaves the output with no value.
        EC2_SUBNET_ROUTE_TABLE_ASSOCIATION | EC2_VPC_GATEWAY_ATTACHMENT => &["Id"],
        // Source: each TRANSIT GATEWAY type's own "Return values" section — the gateway's `Id`
        // and the `TransitGatewayArn` Amazon EC2 built around it, the route table's own
        // `TransitGatewayRouteTableId`, and an attachment's `Id`, whichever of the two types
        // declared it. Each is a value that service assigns, which the create answers
        // ([`crate::state::provisioning::ec2_transit_gateway`]); the names are in the sorted
        // order a resource's own attribute map holds them in.
        EC2_TRANSIT_GATEWAY => &[
            crate::state::provisioning::ec2_transit_gateway::ID_ATTRIBUTE,
            crate::state::provisioning::ec2_transit_gateway::TRANSIT_GATEWAY_ARN_ATTRIBUTE,
        ],
        EC2_TRANSIT_GATEWAY_ROUTE_TABLE => {
            &[crate::state::provisioning::ec2_transit_gateway::ROUTE_TABLE_ID_ATTRIBUTE]
        }
        EC2_TRANSIT_GATEWAY_ATTACHMENT | EC2_TRANSIT_GATEWAY_VPC_ATTACHMENT => {
            &[crate::state::provisioning::ec2_transit_gateway::ID_ATTRIBUTE]
        }
        // Source: each network-PLUMBING type's own "Return values" section — the customer
        // gateway's id, the association's own id, and the prefix list's ARN, owner, id and
        // version. Every one of them is a value Amazon EC2 assigns, which the create answers
        // ([`crate::state::provisioning::ec2_network_plumbing`]).
        crate::state::provisioning::ec2_network_plumbing::EC2_CUSTOMER_GATEWAY => {
            &["CustomerGatewayId"]
        }
        crate::state::provisioning::ec2_network_plumbing::EC2_SUBNET_NETWORK_ACL_ASSOCIATION => {
            &["AssociationId"]
        }
        crate::state::provisioning::ec2_network_plumbing::EC2_PREFIX_LIST => {
            &["Arn", "OwnerId", "PrefixListId", "Version"]
        }
        // Source: `AWS::EC2::VPNConnection`'s own "Return values" section — the connection's
        // `VpnConnectionId`, which is the value Amazon EC2 minted and its `Ref` returns
        // ([`crate::state::provisioning::ec2_vpn_connection`]).
        crate::state::provisioning::ec2_vpn_connection::EC2_VPN_CONNECTION => {
            &[crate::state::provisioning::ec2_vpn_connection::VPN_CONNECTION_ID_ATTRIBUTE]
        }
        // Source: `AWS::EC2::IPAM`'s own "Return values" section — the IPAM's ARN and id, the
        // two default scopes it comes up with, its default resource discovery and the
        // association of it, and the two counts. Only the ID has a form a rule here can
        // compute; the rest are values only that service knows, so each carries the
        // service-assigned stand-in until the create answers
        // ([`crate::state::provisioning::ec2_ipam`]).
        EC2_IPAM => &[
            "Arn",
            "DefaultResourceDiscoveryAssociationId",
            "DefaultResourceDiscoveryId",
            "IpamId",
            "PrivateDefaultScopeId",
            "PublicDefaultScopeId",
            "ResourceDiscoveryAssociationCount",
            "ScopeCount",
        ],
        // Source: `AWS::EC2::IPAMScope`'s own "Return values" section.
        EC2_IPAM_SCOPE => &[
            "Arn",
            "IpamArn",
            "IpamScopeId",
            "IpamScopeType",
            "IsDefault",
            "PoolCount",
        ],
        // Source: `AWS::EC2::IPAMPool`'s own "Return values" section.
        EC2_IPAM_POOL => &[
            "Arn",
            "IpamArn",
            "IpamPoolId",
            "IpamScopeArn",
            "IpamScopeType",
            "PoolDepth",
            "State",
        ],
        // Source: each rule type's own "Return values" section — "Id: the ID of the security
        // group rule", which is the `sgr-…` identifier Amazon EC2 mints for the rule the
        // authorize call added and what that type's `Ref` returns as well.
        EC2_SECURITY_GROUP_INGRESS | EC2_SECURITY_GROUP_EGRESS => &["Id"],
        EC2_VOLUME => &["VolumeId"],
        // Source: `AWS::EC2::LaunchTemplate`'s own "Return values" section — the id EC2
        // assigned the template, and the default and latest version numbers of it.
        EC2_LAUNCH_TEMPLATE => &[
            "DefaultVersionNumber",
            "LatestVersionNumber",
            "LaunchTemplateId",
        ],
        // Source: `AWS::EC2::Instance`'s own "Return values" section — the zone the instance
        // was placed in, its private DNS name and IPv4 address, its public ones, and the VPC it
        // runs in. "Ref returns the ID of the instance", which is the resource's physical id
        // rather than one of these attributes.
        EC2_INSTANCE => &[
            "AvailabilityZone",
            "PrivateDnsName",
            "PrivateIp",
            "PublicDnsName",
            "PublicIp",
            "VpcId",
        ],
        // Source: `AWS::EC2::SpotFleet`'s own "Return values" section — "Id: the ID of the Spot
        // Fleet", which is also what its `Ref` returns.
        EC2_SPOT_FLEET => &["Id"],
        ECS_SERVICE => &["Name"],
        // "Fn::GetAtt … Id: the ID of the task set" — the `ecs-svc/` identifier Amazon ECS
        // mints, which is the only handle every call on a task set takes. (`Ref` returns the
        // triple that service addresses one by, not this attribute.)
        crate::state::provisioner::ecs_task_sets::ECS_TASK_SET => {
            &[crate::state::provisioner::ecs_task_sets::ID_ATTRIBUTE]
        }
        ELB_LISTENER => &["ListenerArn"],
        ELB_LISTENER_RULE => &["IsDefault", "RuleArn"],
        BEDROCK_GUARDRAIL => &["GuardrailArn", "GuardrailId", "Version"],
        // The rest of Amazon Bedrock's own control-plane estate. A guardrail's immutable
        // VERSION publishes the guardrail's id, that guardrail's ARN and the number Amazon
        // Bedrock allocated for the cut; the account's ENFORCED configuration the `ConfigId`
        // it is held under, the guardrail and the revision it enforces, the caller and instant
        // of the install and of the last put, and the kind of owner it is held for; an
        // AUTOMATED REASONING POLICY the ARN and the id that service minted, the revision its
        // create opened, the hash of the definition it was created with and the two instants
        // of its clock; one of its VERSIONS the versioned ARN, the number of the cut, the hash
        // it froze and the instant of the cut; and an INTELLIGENT PROMPT ROUTER the ARN that
        // service minted, the status and the kind it classified the router as and its two
        // instants. Every value that service REPORTS rather than these naming rules can
        // compute reaches the resource off its own answer, exactly as a flow's status and
        // instants do. (A RESOURCE POLICY publishes none: it is a document attached to another
        // resource, and the ARN its own declaration states is the identity its `Ref` returns.)
        BEDROCK_GUARDRAIL_VERSION => BEDROCK_GUARDRAIL_VERSION_ATTRIBUTES,
        BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION => BEDROCK_ENFORCED_GUARDRAIL_ATTRIBUTES,
        BEDROCK_AUTOMATED_REASONING_POLICY => BEDROCK_AUTOMATED_REASONING_POLICY_ATTRIBUTES,
        BEDROCK_AUTOMATED_REASONING_POLICY_VERSION => {
            BEDROCK_AUTOMATED_REASONING_POLICY_VERSION_ATTRIBUTES
        }
        BEDROCK_INTELLIGENT_PROMPT_ROUTER => BEDROCK_PROMPT_ROUTER_ATTRIBUTES,
        // A flow's ARN, the id Amazon Bedrock Agent minted and the DRAFT version it opens
        // with are the return values these naming rules can compute; its `Status` and the two
        // instants are that service's clock and reach the resource off its own report of the
        // flow, exactly as a knowledge base's do.
        BEDROCK_FLOW => &["Arn", "Id", "Version"],
        BEDROCK_KNOWLEDGE_BASE => &["KnowledgeBaseArn", "KnowledgeBaseId"],
        // A retrieval instruction's ARN and the id Amazon Bedrock Agent minted are the return
        // values these naming rules can compute; its two status members and the two instants it
        // keeps are that service's clock and reach the resource off its own report of the
        // instruction, exactly as a knowledge base's status and instants do.
        BEDROCK_RETRIEVAL_INSTRUCTION => BEDROCK_RETRIEVAL_INSTRUCTION_ATTRIBUTES,
        // The id Amazon Bedrock Agent mints for a data source is the one return value these
        // naming rules can compute a stand-in for; its `DataSourceStatus` and the two instants
        // are that service's clock and reach the resource off its own report of the data
        // source, exactly as a knowledge base's status and instants do.
        BEDROCK_DATA_SOURCE => &[BEDROCK_DATA_SOURCE_ID_ATTRIBUTE],
        // A Billing and Cost Management Dashboards dashboard, and a scheduled report on one,
        // each publish the ARN that service minted — the one return value these naming rules
        // compute a stand-in for before the resource exists — beside the instants of its
        // clock, which reach the resource off its own report rather than from here.
        BCM_DASHBOARD => BCM_DASHBOARD_ATTRIBUTES,
        BCM_SCHEDULED_REPORT => BCM_SCHEDULED_REPORT_ATTRIBUTES,
        // A session's ARN and the uuid the Bedrock Agent runtime minted for it are the return
        // values these naming rules can compute; its `SessionStatus` and the two instants it
        // keeps are that service's clock and reach the resource off its own report of the
        // session, exactly as a flow's do.
        BEDROCK_SESSION => BEDROCK_SESSION_ATTRIBUTES,
        // The four Amazon Bedrock Agent AUTHORING types: a prompt publishes the ARN its `Ref`
        // also returns, the id that service minted inside it and the DRAFT version the create
        // opens it in; a prompt VERSION the version's own ARN, the prompt's id and the number
        // the cut was given; a flow VERSION that number and the flow's id, carrying no ARN of
        // its own; and a flow ALIAS the alias ARN, the id that service minted and the flow's id.
        // Each one's instants, and the members a version froze from the resource it was cut
        // from, reach the resource off that service's own answer, exactly as a flow's do.
        BEDROCK_PROMPT => BEDROCK_PROMPT_ATTRIBUTES,
        BEDROCK_PROMPT_VERSION => BEDROCK_PROMPT_VERSION_ATTRIBUTES,
        BEDROCK_FLOW_VERSION => BEDROCK_FLOW_VERSION_ATTRIBUTES,
        BEDROCK_FLOW_ALIAS => BEDROCK_FLOW_ALIAS_ATTRIBUTES,
        // An application inference profile publishes the ARN its `Ref` also returns and the id
        // Amazon Bedrock minted inside it; its `Status`, its `Type` and the two instants that
        // service keeps reach the resource off its own read of the profile, exactly as a
        // session's do.
        BEDROCK_APPLICATION_INFERENCE_PROFILE => BEDROCK_INFERENCE_PROFILE_ATTRIBUTES,
        // A blueprint, a data automation project and a data automation library each publish the
        // ARN Amazon Bedrock Data Automation minted for the resource — the one return value
        // these naming rules compute a stand-in for before the resource exists. Each one's
        // status and the instants of that service's clock reach the resource off its own report
        // of it, exactly as a flow's do.
        BEDROCK_BLUEPRINT => &[BLUEPRINT_ARN_ATTRIBUTE],
        BEDROCK_DATA_AUTOMATION_PROJECT => &[PROJECT_ARN_ATTRIBUTE],
        BEDROCK_DATA_AUTOMATION_LIBRARY => &[LIBRARY_ARN_ATTRIBUTE],
        // A VPC Lattice service network publishes the ARN its `Ref` also returns, the id
        // that service minted and the two instants of its clock; a subscription publishes the
        // same ARN and id beside the monitored resource that service resolved. Only each ARN
        // and the id inside it are values these naming rules compute a stand-in for.
        VPCLATTICE_SERVICE_NETWORK => VPCLATTICE_SERVICE_NETWORK_ATTRIBUTES,
        VPCLATTICE_ACCESS_LOG_SUBSCRIPTION => VPCLATTICE_ACCESS_LOG_SUBSCRIPTION_ATTRIBUTES,
        // A spending limit's ARN is the one return value these naming rules can compute; its
        // `CreatedAt` is Amazon Braket's clock, which reaches the resource off that
        // service's own report of the limit rather than from here, exactly as a knowledge
        // base's instants do.
        // An investigation group's ARN is the one return value these naming rules can compute;
        // the caller Amazon CloudWatch investigations records for it and the two instants of
        // its clock reach the resource off that service's own report of the group rather than
        // from here, exactly as a spending limit's `CreatedAt` does.
        AIOPS_INVESTIGATION_GROUP => &["Arn"],
        // The Amazon EMR Serverless application, publishing the two values that service decides
        // for it: the `applicationId` it minted — which is also what `Ref` returns — and the ARN
        // it built around that id.
        emr_serverless_applications::EMRSERVERLESS_APPLICATION => {
            emr_serverless_applications::EMRSERVERLESS_APPLICATION_ATTRIBUTES
        }
        // The Amazon EMR on EKS virtual cluster, publishing the two values that service decides
        // for it: the `id` it minted — which is also what `Ref` returns — and the ARN it built
        // around that id.
        crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER => {
            crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER_ATTRIBUTES
        }
        // The Amazon EMR on EKS job template and security configuration, each publishing the three
        // values that service decides for one: the ARN it built — which is also what `Ref` returns
        // — the id inside it, and the principal it recorded as having created the resource.
        crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE
        | crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION => {
            crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_RESOURCE_ATTRIBUTES
        }
        // The Agent Registry registry and the record inside one, each publishing the values that
        // control plane reports for it: the ARN it minted, the id inside that ARN — and, for a
        // record, the ARN of the registry holding it — beside the status it reports the resource
        // in and the two instants of its clock
        // ([`crate::state::provisioner::agent_registry_resources`]).
        crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY => {
            crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY_ATTRIBUTES
        }
        crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY_RECORD => {
            crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_RECORD_ATTRIBUTES
        }
        // The three DevOps Agent types, each publishing the values that control plane reports
        // for it: the space's own id and the ARN built around it beside the two instants of its
        // clock, the association's id and the space holding it beside the validation status that
        // service reports, and the connection's ARN beside the type the mode put it in and the
        // status its asynchronous creation settles at
        // ([`crate::state::provisioner::devops_agent_resources`]).
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_AGENT_SPACE => {
            crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_AGENT_SPACE_ATTRIBUTES
        }
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION => {
            crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION_ATTRIBUTES
        }
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION => {
            crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION_ATTRIBUTES
        }
        BRAKET_SPENDING_LIMIT => &["SpendingLimitArn"],
        // An Amazon Polly lexicon publishes the one read-only value its type carries, which
        // is the handle the lexicon is read back by — its ARN, which that service reports for
        // the lexicon and which this type's `Ref` returns too. It is built from the name the
        // declaration states rather than minted by Amazon Polly, so the naming rules compute
        // it from the declaration itself.
        POLLY_LEXICON => POLLY_LEXICON_ATTRIBUTES,
        // An AWS Chatbot custom action publishes the one read-only value its type carries,
        // which is the handle every call of that service on an action takes — its ARN, which
        // this type's `Ref` returns too. It is built from the `ActionName` the declaration
        // states rather than minted by AWS Chatbot, so the naming rules compute it from the
        // declaration itself.
        CHATBOT_CUSTOM_ACTION => CHATBOT_CUSTOM_ACTION_ATTRIBUTES,
        // An AWS Support Authorization support permit publishes the ARN that service stores it
        // under — which this type's `Ref` returns too — and the identifier that ARN carries.
        // Both are built from the `Name` the declaration states rather than minted by that
        // service, so the naming rules compute them from the declaration itself; the status the
        // permit is in and the instant it was created at reach the resource off that service's
        // own report of the permit instead.
        SUPPORTAUTHZ_SUPPORT_PERMIT => SUPPORTAUTHZ_SUPPORT_PERMIT_ATTRIBUTES,
        // An Amazon GameLift Servers build and a Realtime script each publish the id that
        // service minted and the ARN built around it, which are the two return values these
        // naming rules compute a stand-in for before the resource exists.
        GAMELIFT_BUILD => GAMELIFT_BUILD_ATTRIBUTES,
        GAMELIFT_SCRIPT => GAMELIFT_SCRIPT_ATTRIBUTES,
        // The six Amazon GameLift Servers game-hosting ESTATE types: an alias and a fleet
        // each publish the id that service minted and the ARN built around it, and each of
        // the four types the declaration NAMES publishes the one ARN that service names the
        // resource by.
        GAMELIFT_ALIAS => GAMELIFT_ALIAS_ATTRIBUTES,
        GAMELIFT_LOCATION => GAMELIFT_LOCATION_ATTRIBUTES,
        GAMELIFT_FLEET => GAMELIFT_FLEET_ATTRIBUTES,
        GAMELIFT_GAME_SESSION_QUEUE
        | GAMELIFT_MATCHMAKING_RULE_SET
        | GAMELIFT_MATCHMAKING_CONFIGURATION => GAMELIFT_NAMED_ATTRIBUTES,
        // Each AWS End User Messaging SMS and Voice type publishes the ARN that service
        // minted for the resource, and the four whose identity that service assigns publish
        // the identifier inside it beside it. (A RESOURCE POLICY publishes none: its one
        // return value is the ARN its `Ref` returns.)
        SMSVOICE_CONFIGURATION_SET | SMSVOICE_OPT_OUT_LIST => SMSVOICE_NAMED_ATTRIBUTES,
        SMSVOICE_PROTECT_CONFIGURATION => SMSVOICE_PROTECT_CONFIGURATION_ATTRIBUTES,
        SMSVOICE_RCS_AGENT => SMSVOICE_RCS_AGENT_ATTRIBUTES,
        SMSVOICE_REGISTRATION => SMSVOICE_REGISTRATION_ATTRIBUTES,
        SMSVOICE_REGISTRATION_ATTACHMENT => SMSVOICE_REGISTRATION_ATTACHMENT_ATTRIBUTES,
        // Each Amazon VPC Lattice RESOURCE-ACCESS type publishes the ARN that service minted
        // and the id inside it, which are the two return values these naming rules compute a
        // stand-in for before the resource exists. The VPC association publishes two more:
        // the instant that service recorded it at and the status it reports it in, neither of
        // which these rules compute — each reaches the resource off that service's own report
        // of the association.
        VPCLATTICE_RESOURCE_GATEWAY
        | VPCLATTICE_RESOURCE_CONFIGURATION
        | VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION => {
            VPCLATTICE_RESOURCE_ACCESS_ATTRIBUTES
        }
        VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION => VPCLATTICE_VPC_ASSOCIATION_ATTRIBUTES,
        // An AWS HealthLake FHIR data store publishes the four read-only values its own
        // "Return values" section names, and a data transformation profile the five its own
        // does; only each resource's ARN and the id inside it, and the version and target
        // format a created profile's own contract states, are values these naming rules
        // compute, the store's endpoint and status and the profile's instant reaching the
        // resource off that service's own report of it.
        HEALTHLAKE_FHIR_DATASTORE => HEALTHLAKE_FHIR_DATASTORE_ATTRIBUTES,
        HEALTHLAKE_DATA_TRANSFORMATION_PROFILE => HEALTHLAKE_PROFILE_ATTRIBUTES,
        // An AWS HealthImaging data store publishes the five read-only values its own "Return
        // values" section names; only the id that service minted and the ARN built around it
        // are values these naming rules compute a stand-in for, the status it reports the
        // store in and the two instants of its clock reaching the resource off that service's
        // own report of it.
        crate::state::provisioner::health_imaging_datastores::HEALTH_IMAGING_DATASTORE => {
            crate::state::provisioner::health_imaging_datastores::HEALTH_IMAGING_DATASTORE_ATTRIBUTES
        }
        // Each Amazon SES Mail Manager resource publishes the ARN that service minted and the
        // identifier inside it, which are the two return values these naming rules compute a
        // stand-in for before the resource exists; an ARCHIVE publishes its `ArchiveState`
        // beside them, which is that service's own and reaches the resource off its report of
        // the archive rather than from here.
        SES_MAILMANAGER_ADDRESS_LIST => SES_MAILMANAGER_ADDRESS_LIST_ATTRIBUTES,
        SES_MAILMANAGER_ARCHIVE => SES_MAILMANAGER_ARCHIVE_ATTRIBUTES,
        SES_MAILMANAGER_RELAY => SES_MAILMANAGER_RELAY_ATTRIBUTES,
        SES_MAILMANAGER_RULE_SET => SES_MAILMANAGER_RULE_SET_ATTRIBUTES,
        SES_MAILMANAGER_TRAFFIC_POLICY => SES_MAILMANAGER_TRAFFIC_POLICY_ATTRIBUTES,
        // Each Amazon IVS real-time resource publishes the ARN that service minted, which is
        // the one return value these naming rules compute a stand-in for before the resource
        // exists; a public key's `Fingerprint`, a stage's `ActiveSessionId` and an ingest
        // configuration's `ParticipantId`, `State` and `StreamKey` stand beside it, each
        // being that service's own and reaching the resource off its report of the resource
        // rather than from here.
        IVS_ENCODER_CONFIGURATION => IVS_ENCODER_CONFIGURATION_ATTRIBUTES,
        IVS_PUBLIC_KEY => IVS_PUBLIC_KEY_ATTRIBUTES,
        IVS_STAGE => IVS_STAGE_ATTRIBUTES,
        IVS_INGEST_CONFIGURATION => IVS_INGEST_CONFIGURATION_ATTRIBUTES,
        IVS_STORAGE_CONFIGURATION => IVS_STORAGE_CONFIGURATION_ATTRIBUTES,
        // Each Amazon IVS LOW-LATENCY resource publishes the ARN that service minted, which
        // is the one return value these naming rules compute a stand-in for before the
        // resource exists; a channel's `IngestEndpoint` and `PlaybackUrl`, a stream key's
        // `Value`, a playback key pair's `Fingerprint` and a recording configuration's
        // `State` stand beside it, each being that service's own and reaching the resource
        // off its report of the resource rather than from here.
        IVS_CHANNEL => IVS_CHANNEL_ATTRIBUTES,
        IVS_STREAM_KEY => IVS_STREAM_KEY_ATTRIBUTES,
        IVS_PLAYBACK_KEY_PAIR => IVS_PLAYBACK_KEY_PAIR_ATTRIBUTES,
        IVS_RECORDING_CONFIGURATION => IVS_RECORDING_CONFIGURATION_ATTRIBUTES,
        IVS_PLAYBACK_RESTRICTION_POLICY => IVS_PLAYBACK_RESTRICTION_POLICY_ATTRIBUTES,
        // Either Amazon IVS Chat resource publishes the ARN that service minted and the
        // identifier inside it, which are the return values these naming rules compute a
        // stand-in for before the resource exists; a logging configuration's `State` stands
        // beside them, being that service's own and reaching the resource off its report of
        // the configuration rather than from here.
        IVSCHAT_ROOM => IVSCHAT_ROOM_ATTRIBUTES,
        IVSCHAT_LOGGING_CONFIGURATION => IVSCHAT_LOGGING_CONFIGURATION_ATTRIBUTES,
        // Each of the three NAMED AWS Elemental MediaPackage v2 types publishes the ARN these
        // naming rules compose from the hierarchy of names the declaration states, beside the
        // read-only values that service decides — the two instants it keeps for the resource
        // and, for a channel group, the egress domain it announces the group under — which
        // reach the resource off that service's own answer rather than from here. (Neither
        // POLICY type publishes an attribute: a policy is the document ON one of them, and its
        // whole identity is the names its call addresses it by.)
        MEDIAPACKAGEV2_CHANNEL_GROUP => MEDIAPACKAGEV2_CHANNEL_GROUP_ATTRIBUTES,
        MEDIAPACKAGEV2_CHANNEL => MEDIAPACKAGEV2_CHANNEL_ATTRIBUTES,
        MEDIAPACKAGEV2_ORIGIN_ENDPOINT => MEDIAPACKAGEV2_ORIGIN_ENDPOINT_ATTRIBUTES,
        // A Direct Connect gateway and a resiliency group each publish the identifier AWS
        // Direct Connect minted for them, which is the one return value these naming rules
        // compute a stand-in for before the resource exists.
        DIRECT_CONNECT_GATEWAY => DIRECT_CONNECT_GATEWAY_ATTRIBUTES,
        DIRECT_CONNECT_RESILIENCY_GROUP => DIRECT_CONNECT_RESILIENCY_GROUP_ATTRIBUTES,
        // Either Directory Service directory publishes the `Alias` that service answers its
        // access URL under — the directory id itself until an alias is assigned — and a
        // Simple AD the `DirectoryId` it minted beside it. Their `DnsIpAddresses` is a LIST,
        // so no attribute carries it ([`DIRECTORY_SERVICE_MICROSOFT_AD_ATTRIBUTES`]).
        DIRECTORY_SERVICE_MICROSOFT_AD => DIRECTORY_SERVICE_MICROSOFT_AD_ATTRIBUTES,
        DIRECTORY_SERVICE_SIMPLE_AD => DIRECTORY_SERVICE_SIMPLE_AD_ATTRIBUTES,
        // The private Amazon ECR registry's own SIGNING CONFIGURATION publishes the registry it
        // belongs to, which these naming rules compute from the account this emulator mints.
        ECR_SIGNING_CONFIGURATION => ECR_SIGNING_CONFIGURATION_ATTRIBUTES,
        // ...and that registry's own SCANNING CONFIGURATION publishes the same one, for the same
        // reason: the resource is the configuration of a registry, so the registry it belongs to
        // is what it reports.
        ECR_REGISTRY_SCANNING_CONFIGURATION => ECR_REGISTRY_SCANNING_CONFIGURATION_ATTRIBUTES,
        // ...and so do the registry's own POLICY and its REPLICATION CONFIGURATION, for the same
        // reason: each is a document of a registry, so the registry it belongs to is what it
        // reports.
        ECR_REGISTRY_POLICY | ECR_REPLICATION_CONFIGURATION => ECR_REGISTRY_DOCUMENT_ATTRIBUTES,
        // A repository creation template publishes the two instants that registry's own clock
        // recorded for it, each read off its answer
        // ([`crate::state::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE`]).
        crate::state::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE => {
            ECR_REPOSITORY_CREATION_TEMPLATE_ATTRIBUTES
        }
        // The account's own AUTOSHIFT OBSERVER NOTIFICATION STATUS publishes the account and
        // the Region whose setting it is — the two parts of its identity, both values these
        // naming rules compute. (A ZONAL AUTOSHIFT CONFIGURATION publishes none: the records
        // ARC holds for the resource are the properties the declaration states, and its
        // identity is the `ResourceIdentifier` its `Ref` returns.)
        crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS => {
            crate::state::provisioner::arc_zonal_shift::AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS_ATTRIBUTES
        }
        // A REGION SWITCH plan of the same service publishes the ARN that service minted for it
        // — the string its `Ref` returns as well — beside the two read-only members of the
        // plan's own record, the account that owns it and the version it is held at. All three
        // are values only that service can produce, so each reaches the resource off the
        // create's own answer ([`crate::state::provisioner::arc_region_switch_plans`]).
        crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN => {
            crate::state::provisioner::arc_region_switch_plans::PLAN_ATTRIBUTES
        }
        // An AWS CodeConnections CONNECTION publishes the ARN that service minted for it — the
        // string its `Ref` returns as well — beside the status it holds the connection in and
        // the account that owns it; a HOST publishes its own ARN, the id inside that ARN and the
        // status that service holds the host in. Each is a value only that service can produce,
        // so each reaches the resource off its own answer
        // ([`crate::state::provisioner::codeconnections_resources`]).
        crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION => {
            crate::state::provisioner::codeconnections_resources::CONNECTION_ATTRIBUTES
        }
        // The connection of that API's earlier endpoint publishes the same three values, read off
        // that endpoint's own answer ([`crate::state::provisioner::codestarconnections_resources`]).
        crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION => {
            crate::state::provisioner::codeconnections_resources::CONNECTION_ATTRIBUTES
        }
        crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST => {
            crate::state::provisioner::codeconnections_resources::HOST_ATTRIBUTES
        }
        // An AWS Auto Scaling SCALING PLAN publishes the ARN built around the name it was created
        // under — the string its `Ref` returns as well — beside that name and the VERSION that
        // service assigned it, the two members of the `ScalingPlan` record its own read answers
        // ([`crate::state::provisioner::autoscaling_plans`]).
        crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN => {
            crate::state::provisioner::autoscaling_plans::SCALING_PLAN_ATTRIBUTES
        }
        // An Application Signals service level objective publishes the ARN these naming rules
        // compute from its name beside the four read-only values that service decides; a
        // GROUPING CONFIGURATION publishes the one instant its put recorded; and an
        // INSTRUMENTATION CONFIG publishes the ARN, the instant and the location hash that
        // service answered for the point it recorded.
        APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE => APPLICATION_SIGNALS_SLO_ATTRIBUTES,
        APPLICATION_SIGNALS_GROUPING_CONFIGURATION => {
            APPLICATION_SIGNALS_GROUPING_CONFIGURATION_ATTRIBUTES
        }
        APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG => {
            APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_ATTRIBUTES
        }
        // A training dataset publishes the ARN Clean Rooms ML minted for it, which is the one
        // return value these naming rules compute a stand-in for before it exists; its
        // `Status` is that service's own to report and reaches the resource off its report of
        // the created dataset rather than from here, exactly as a spending limit's `CreatedAt`
        // does.
        CLEANROOMSML_TRAINING_DATASET => &[CLEANROOMSML_TRAINING_DATASET_ARN_ATTRIBUTE],
        // A Clean Rooms collaboration and membership each publish the ARN that service built
        // around the uuid it minted beside that uuid itself — what either type's `Ref`
        // returns — and a membership publishes its collaboration's ARN and creator account
        // too, which Clean Rooms resolves from the collaboration it joined. A Clean Rooms ML
        // configured model algorithm publishes the ARN that service minted, and its
        // ASSOCIATION that ARN beside the membership it was made under and the collaboration
        // Clean Rooms ML resolved from that membership.
        cleanrooms_estate::CLEANROOMS_COLLABORATION => cleanrooms_estate::COLLABORATION_ATTRIBUTES,
        cleanrooms_estate::CLEANROOMS_MEMBERSHIP => cleanrooms_estate::MEMBERSHIP_ATTRIBUTES,
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM => {
            &[cleanrooms_estate::CONFIGURED_MODEL_ALGORITHM_ARN_ATTRIBUTE]
        }
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION => {
            cleanrooms_estate::CONFIGURED_MODEL_ALGORITHM_ASSOCIATION_ATTRIBUTES
        }
        // A Clean Rooms configured table publishes the ARN that service built around the uuid it
        // minted beside that uuid itself, and its ASSOCIATION the same pair. An ANALYSIS
        // TEMPLATE and a PRIVACY BUDGET TEMPLATE publish those two beside the collaboration
        // Clean Rooms resolved from the membership they belong to, as its ARN and as its uuid.
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE => {
            cleanrooms_tables::CONFIGURED_TABLE_ATTRIBUTES
        }
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION => {
            cleanrooms_tables::CONFIGURED_TABLE_ASSOCIATION_ATTRIBUTES
        }
        cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE => {
            cleanrooms_tables::ANALYSIS_TEMPLATE_ATTRIBUTES
        }
        cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE => {
            cleanrooms_tables::PRIVACY_BUDGET_TEMPLATE_ATTRIBUTES
        }
        // A Quick Setup configuration manager publishes the ARN that service minted for it,
        // which is the one return value these naming rules compute a stand-in for before it
        // exists; its `CreatedAt`, `LastModifiedAt` and `StatusSummaries` are that service's
        // own to report and reach the resource off its report of the created manager rather
        // than from here, exactly as a spending limit's `CreatedAt` does.
        SSM_QUICKSETUP_CONFIGURATION_MANAGER => {
            &[SSM_QUICKSETUP_CONFIGURATION_MANAGER_ARN_ATTRIBUTE]
        }
        // A CloudHSM cluster publishes the ARN its `Ref` also returns and the five read-only
        // values CloudHSM reports for it; only the ARN and the id inside it are values these
        // naming rules compute a stand-in for, the rest reaching the resource off that
        // service's own description of the created cluster.
        CLOUDHSM_CLUSTER => CLOUDHSM_CLUSTER_ATTRIBUTES,
        // The three Amazon Managed Service for Prometheus types that publish a return value of
        // their own: a WORKSPACE's ARN, the id that service minted inside it and the Prometheus
        // endpoint it serves the workspace at; an ANOMALY DETECTOR's ARN and the id inside it;
        // and a RULE GROUPS NAMESPACE's ARN. (An `AWS::APS::ResourcePolicy` publishes none: it is
        // the document attached to one workspace, and the `WorkspaceArn` its own declaration
        // states is the identity its `Ref` returns.)
        APS_WORKSPACE => APS_WORKSPACE_ATTRIBUTES,
        APS_ANOMALY_DETECTOR => APS_ANOMALY_DETECTOR_ATTRIBUTES,
        APS_RULE_GROUPS_NAMESPACE => APS_RULE_GROUPS_NAMESPACE_ATTRIBUTES,
        // A hypervisor publishes the ARN Backup Gateway minted for it, which is the one return
        // value these naming rules compute a stand-in for before it exists.
        BACKUP_GATEWAY_HYPERVISOR => BACKUP_GATEWAY_HYPERVISOR_ATTRIBUTES,
        // An analyzer publishes the ARN IAM Access Analyzer records for it, which these naming
        // rules compute from the name the declaration states; an ARCHIVE RULE of one publishes
        // that same ARN with the rule's own name beneath it, beside the two instants that
        // service keeps for the rule — its own clock, which reach the resource off its report of
        // the rule rather than from here, exactly as a spending limit's `CreatedAt` does.
        access_analyzer::ACCESSANALYZER_ANALYZER => access_analyzer::ANALYZER_ATTRIBUTES,
        access_analyzer::ACCESSANALYZER_ARCHIVE_RULE => access_analyzer::ARCHIVE_RULE_ATTRIBUTES,
        // An IoT SiteWise asset model publishes the id that service mints for it and the ARN
        // built around that id — the two return values these naming rules compute a stand-in
        // for before the model exists.
        IOTSITEWISE_ASSET_MODEL => IOTSITEWISE_ASSET_MODEL_ATTRIBUTES,
        // An IoT Core Device Advisor suite definition publishes the id that service mints for
        // it, the ARN built around that id, and the version label it keeps the suite's live
        // configuration under — the three return values these naming rules compute a stand-in
        // for before the suite exists.
        IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION => {
            IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION_ATTRIBUTES
        }
        // A retention rule publishes the ARN and the identifier Recycle Bin minted for it and
        // the lock state it keeps, all three of which these naming rules compute a stand-in
        // for before the rule exists.
        RBIN_RULE => RBIN_RULE_ATTRIBUTES,
        // A RAM resource share publishes the ARN that service minted for it, and a customer
        // managed permission that ARN beside the version in force, the kind of managed
        // permission it is and whether it is its resource type's default — each of which these
        // naming rules compute a stand-in for before the resource exists.
        crate::state::provisioner::ram_resource_sharing::RAM_RESOURCE_SHARE => {
            crate::state::provisioner::ram_resource_sharing::RAM_RESOURCE_SHARE_ATTRIBUTES
        }
        crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION => {
            crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION_ATTRIBUTES
        }
        // A lifecycle policy publishes the ARN Amazon Data Lifecycle Manager built around the
        // id it minted, which these naming rules compute a stand-in for before the policy
        // exists.
        DLM_LIFECYCLE_POLICY => DLM_LIFECYCLE_POLICY_ATTRIBUTES,
        // A run group publishes the ARN AWS HealthOmics built around the id it minted, the
        // instant it recorded the group at and that id itself — the three values these naming
        // rules compute a stand-in for before the group exists.
        OMICS_RUN_GROUP => OMICS_RUN_GROUP_ATTRIBUTES,
        // The other five `AWS::Omics::*` types this emulator provisions, whose published return
        // values live beside the arms that read each off that service's own report of the
        // resource ([`crate::state::provisioner::omics_resources`]).
        resource_type
            if crate::state::provisioner::omics_resources::omics_resource_of(resource_type)
                .is_some() =>
        {
            crate::state::provisioner::omics_resources::omics_attribute_names(resource_type)
        }
        // Each AWS Resilience Hub V2 resource publishes what that control plane minted for it:
        // the ARN for a policy, a service and a system (with the `SystemId` inside it for the
        // last), and the identifier for each of the two children, whose other half is the
        // parent its own declaration states.
        resiliencehubv2::RESILIENCEHUBV2_POLICY => {
            resiliencehubv2::RESILIENCEHUBV2_POLICY_ATTRIBUTES
        }
        resiliencehubv2::RESILIENCEHUBV2_SERVICE => {
            resiliencehubv2::RESILIENCEHUBV2_SERVICE_ATTRIBUTES
        }
        resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION => {
            resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION_ATTRIBUTES
        }
        resiliencehubv2::RESILIENCEHUBV2_SYSTEM => {
            resiliencehubv2::RESILIENCEHUBV2_SYSTEM_ATTRIBUTES
        }
        resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY => {
            resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY_ATTRIBUTES
        }
        // The Amazon DataZone governance domain publishes the ARN that control plane built
        // around the `DomainId` it minted and that identifier itself; each resource a domain
        // holds publishes the identifier that service minted for it, the domain it was created
        // in and the instant that service recorded it at — the other half of its `Ref` being
        // the domain its own declaration states.
        crate::state::provisioner::datazone_resources::DATAZONE_DOMAIN => {
            crate::state::provisioner::datazone_resources::DATAZONE_DOMAIN_ATTRIBUTES
        }
        crate::state::provisioner::datazone_resources::DATAZONE_PROJECT => {
            crate::state::provisioner::datazone_resources::DATAZONE_PROJECT_ATTRIBUTES
        }
        crate::state::provisioner::datazone_resources::DATAZONE_ENVIRONMENT_PROFILE => {
            crate::state::provisioner::datazone_resources::DATAZONE_ENVIRONMENT_PROFILE_ATTRIBUTES
        }
        crate::state::provisioner::datazone_resources::DATAZONE_PROJECT_PROFILE => {
            crate::state::provisioner::datazone_resources::DATAZONE_PROJECT_PROFILE_ATTRIBUTES
        }
        // Each AWS Network Security Manager entity publishes the ARN that service minted for
        // it, the id inside that ARN and the entity's own status, the first two of which these
        // naming rules compute a stand-in for before the entity exists.
        NETWORK_SECURITY_MANAGER_RULE => NETWORK_SECURITY_MANAGER_RULE_ATTRIBUTES,
        NETWORK_SECURITY_MANAGER_TEMPLATE => NETWORK_SECURITY_MANAGER_TEMPLATE_ATTRIBUTES,
        NETWORK_SECURITY_MANAGER_POLICY => NETWORK_SECURITY_MANAGER_POLICY_ATTRIBUTES,
        NETWORK_SECURITY_MANAGER_SCOPE => NETWORK_SECURITY_MANAGER_SCOPE_ATTRIBUTES,
        // A Neptune Analytics graph publishes the endpoint, the ARN and the id that service
        // produces for it, all three of which these naming rules compute a stand-in for
        // before the graph exists; a SNAPSHOT of one publishes the ARN and the id that
        // service produces for it.
        NEPTUNE_GRAPH_GRAPH => NEPTUNE_GRAPH_GRAPH_ATTRIBUTES,
        NEPTUNE_GRAPH_GRAPH_SNAPSHOT => NEPTUNE_GRAPH_SNAPSHOT_ATTRIBUTES,
        // An Amazon Detective behavior graph publishes the one value its own "Return values"
        // section names: the ARN Detective drew for it, which is also what its `Ref` returns.
        DETECTIVE_GRAPH => DETECTIVE_GRAPH_ATTRIBUTES,
        // A licence endpoint of AWS Deadline Cloud publishes the ARN that service holds it
        // under, the DNS name it announces the licence plane at, the id it minted, and the
        // status and status message it reports for the endpoint; a metered product of one
        // publishes the family, the port and the vendor that service's catalogue publishes for
        // the product. The catalogue lives beside the arms that read those values off that
        // service's own answers
        // ([`crate::state::provisioner::deadline_resources`]), so the two cannot name the same
        // attribute differently.
        deadline_resources::DEADLINE_LICENSE_ENDPOINT => {
            deadline_resources::LICENSE_ENDPOINT_ATTRIBUTE_NAMES
        }
        deadline_resources::DEADLINE_METERED_PRODUCT => {
            deadline_resources::METERED_PRODUCT_ATTRIBUTE_NAMES
        }
        // An IAM Identity Center identity-store group publishes the `GroupId` the store minted
        // for it, and a membership of one the `MembershipId` it minted for the membership — in
        // each case the single value the type's own "Return values" section names beside the
        // `Ref` that carries the same string.
        IDENTITYSTORE_GROUP => identitystore_resources::IDENTITYSTORE_GROUP_ATTRIBUTES,
        IDENTITYSTORE_GROUP_MEMBERSHIP => {
            identitystore_resources::IDENTITYSTORE_GROUP_MEMBERSHIP_ATTRIBUTES
        }
        // An Amazon CodeGuru Profiler profiling group publishes the one value its own "Return
        // values" section names: the ARN that service identifies the group by, beside the `Ref`
        // that carries the group's own name.
        CODEGURUPROFILER_PROFILING_GROUP => CODEGURUPROFILER_PROFILING_GROUP_ATTRIBUTES,
        // Each Security Hub V2 resource publishes what that service reports for it: the
        // subscription's ARN, the aggregator's ARN beside the Region it aggregates into, and
        // the rule's ARN and identifier beside the two instants of its own clock.
        securityhub_v2::SECURITYHUB_HUB_V2 => securityhub_v2::SECURITYHUB_HUB_V2_ATTRIBUTES,
        securityhub_v2::SECURITYHUB_AGGREGATOR_V2 => {
            securityhub_v2::SECURITYHUB_AGGREGATOR_V2_ATTRIBUTES
        }
        securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2 => {
            securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2_ATTRIBUTES
        }
        // Each Amazon Redshift Serverless resource publishes the values that service reports
        // for it, under the prefix its own "Return values" section names — the catalogue living
        // beside the arms that read them off that service's answers
        // ([`crate::state::provisioner::redshift_serverless`]), so the two cannot name the same
        // attribute differently.
        redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE => {
            redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE_ATTRIBUTE_NAMES
        }
        redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP => {
            redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP_ATTRIBUTE_NAMES
        }
        redshift_serverless::REDSHIFT_SERVERLESS_SNAPSHOT => {
            redshift_serverless::REDSHIFT_SERVERLESS_SNAPSHOT_ATTRIBUTE_NAMES
        }
        // An Amazon AppFlow connector profile publishes the ARN that service minted for it and
        // the handle it holds the profile's credentials under, the catalogue living beside the
        // arms that read them off that service's own answer.
        appflow_connector_profiles::APPFLOW_CONNECTOR_PROFILE => {
            appflow_connector_profiles::CONNECTOR_PROFILE_ATTRIBUTE_NAMES
        }
        // An Amazon AppFlow FLOW publishes the one value its own "Return values" section names:
        // the ARN that service minted for it, the catalogue living beside the arms that read it
        // off that service's own answer.
        appflow_flows::APPFLOW_FLOW => appflow_flows::FLOW_ATTRIBUTE_NAMES,
        // The same service's registered CONNECTOR publishes the one value its own "Return values"
        // section names: the ARN that service minted for the registration, the catalogue living
        // beside the arms that read it off that service's own answer.
        appflow_connectors::APPFLOW_CONNECTOR => appflow_connectors::CONNECTOR_ATTRIBUTE_NAMES,
        // An Amazon CloudWatch Internet Monitor monitor publishes the five values its own "Return
        // values" section names, beside the `Ref` that carries the monitor's own name.
        internetmonitor_monitors::INTERNETMONITOR_MONITOR => {
            internetmonitor_monitors::MONITOR_ATTRIBUTE_NAMES
        }
        // An Amazon AppIntegrations data integration publishes the ARN that service built
        // around the id it minted and that id itself, the catalogue living beside the arms
        // that read both off that service's own answer.
        appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION => {
            appintegrations_data_integrations::DATA_INTEGRATION_ATTRIBUTE_NAMES
        }
        // The same service's APPLICATION publishes the ARN it minted for the application and the
        // id inside that ARN, and its EVENT INTEGRATION the ARN it minted for the integration —
        // each catalogue living beside the arms that read them off that service's own answers.
        appintegrations_resources::APPINTEGRATIONS_APPLICATION => {
            appintegrations_resources::APPLICATION_ATTRIBUTE_NAMES
        }
        appintegrations_resources::APPINTEGRATIONS_EVENT_INTEGRATION => {
            appintegrations_resources::EVENT_INTEGRATION_ATTRIBUTE_NAMES
        }
        AMPLIFYUIBUILDER_COMPONENT | AMPLIFYUIBUILDER_THEME => AMPLIFYUIBUILDER_TIMED_ATTRIBUTES,
        AMPLIFYUIBUILDER_FORM => AMPLIFYUIBUILDER_ATTRIBUTES,
        // A hosted configuration version publishes the version number AppConfig minted for the
        // content, and a deployment the number it allocated for the rollout beside the
        // `DeploymentState` it reports that rollout in — each a value only that service produces,
        // which these naming rules compute a stand-in for before the resource exists.
        APPCONFIG_HOSTED_CONFIGURATION_VERSION => &[APPCONFIG_VERSION_NUMBER_ATTRIBUTE],
        APPCONFIG_DEPLOYMENT => APPCONFIG_DEPLOYMENT_ATTRIBUTES,
        // An experiment RUN publishes the number AppConfig issued for it and the status that
        // service reports the run in — both values only it produces, which these naming rules
        // compute a stand-in for before the run exists.
        APPCONFIG_EXPERIMENT_RUN => APPCONFIG_EXPERIMENT_RUN_ATTRIBUTES,
        AMPLIFY_APP => AMPLIFY_APP_ATTRIBUTES,
        AMPLIFY_BRANCH => AMPLIFY_BRANCH_ATTRIBUTES,
        MWAA_ENVIRONMENT => MWAA_ENVIRONMENT_ATTRIBUTES,
        // A Kinesis Video Streams stream and signaling channel each publish the ARN that
        // service minted for the resource, which is the one return value these naming rules
        // compute a stand-in for before the resource exists.
        KINESISVIDEO_STREAM | KINESISVIDEO_SIGNALING_CHANNEL => KINESISVIDEO_ATTRIBUTES,
        CUSTOMER_PROFILES_DOMAIN => CUSTOMER_PROFILES_DOMAIN_ATTRIBUTES,
        // Each Amazon Connect Cases resource publishes the ARN that service minted for it and
        // the identifier that ARN is built around — a domain its status beside them — the
        // catalogue living beside the arms that read each off that service's own answer.
        other
            if crate::state::provisioner::cases_resources::attribute_names(other).is_some() =>
        {
            crate::state::provisioner::cases_resources::attribute_names(other)
                .unwrap_or_default()
        }
        "AWS::BedrockAgentCore::Memory" => &["MemoryArn", "MemoryId"],
        "AWS::BedrockAgentCore::Runtime" => {
            &["AgentRuntimeArn", "AgentRuntimeId", "AgentRuntimeVersion"]
        }
        "AWS::BedrockAgentCore::CodeInterpreter" => &["CodeInterpreterArn", "CodeInterpreterId"],
        "AWS::BedrockAgentCore::Browser"
        | crate::state::provisioner::BEDROCK_AGENTCORE_BROWSER_CUSTOM => {
            &["BrowserArn", "BrowserId"]
        }
        "AWS::BedrockAgentCore::Gateway" => &["GatewayArn", "GatewayId"],
        // Each of the rest of that estate publishes the identifier the control plane minted
        // for the resource and the ARN built around it, the names living beside the arms that
        // read both off that service's own answer. (A resource POLICY publishes none, and
        // answers the empty list the default arm below would have given it.)
        other if agentcore_estate_attribute_names(other).is_some() => {
            agentcore_estate_attribute_names(other).unwrap_or_default()
        }
        // A gateway TARGET publishes the id the control plane minted for it beside the ARN of
        // the gateway it is served by, both read off that create's own answer.
        crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY_TARGET => {
            crate::state::provisioner::bedrock_agentcore_gateways::GATEWAY_TARGET_ATTRIBUTE_NAMES
        }
        "AWS::BedrockAgentCore::WorkloadIdentity" => &["Name", "WorkloadIdentityArn"],
        "AWS::RUM::AppMonitor" => &["Id"],
        // An Amazon WorkSpaces connection alias publishes the identifier that service minted for
        // it beside the state it reports the alias in, and an IP access control group the ARN its
        // `Ref` returns beside the `GroupId` inside it; both catalogues live beside the arms that
        // read them off each create's own answer.
        crate::state::provisioning::workspaces_resources::WORKSPACES_CONNECTION_ALIAS => {
            crate::state::provisioning::workspaces_resources::WORKSPACES_CONNECTION_ALIAS_ATTRIBUTES
        }
        crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP => {
            crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP_ATTRIBUTES
        }
        "AWS::CloudWatch::Alarm" => &["Arn"],
        crate::state::provisioner::cloudwatch_composite_alarms::CLOUDWATCH_COMPOSITE_ALARM => {
            &["Arn"]
        }
        CODEBUILD_REPORT_GROUP => &["Arn"],
        CODEBUILD_PROJECT => &["Arn"],
        CLOUDWATCH_METRIC_STREAM => &["Arn", "CreationDate", "LastUpdateDate", "State"],
        CODEARTIFACT_DOMAIN => &["Arn", "EncryptionKey", "Name", "Owner"],
        CODEARTIFACT_REPOSITORY => &["Arn", "DomainOwner", "Name"],
        COGNITO_USER_POOL => &["Arn", "ProviderName", "ProviderURL"],
        COGNITO_USER_POOL_CLIENT => &["ClientId", "ClientSecret"],
        // Each MANAGED LOGIN type publishes the one identifier Amazon Cognito minted for the
        // resource, which these naming rules compute a stand-in for before it exists; the
        // catalogue lives beside the arms that read it off that create's own answer. (None of
        // the four CONFIGURATION types beside them publishes an attribute at all: what
        // identifies one is the level its record is stored at, which the stack already records
        // as the resource's own identity.)
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_MANAGED_LOGIN_BRANDING => {
            crate::state::provisioner::cognito_user_pool_bindings::MANAGED_LOGIN_BRANDING_ATTRIBUTES
        }
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_TERMS => {
            crate::state::provisioner::cognito_user_pool_bindings::TERMS_ATTRIBUTES
        }
        FIS_EXPERIMENT_TEMPLATE => &["Id"],
        CLOUDFRONT_DISTRIBUTION => &["DomainName", "Id"],
        CLOUDFRONT_ORIGIN_ACCESS_CONTROL => &["Id"],
        CLOUDFRONT_ORIGIN_ACCESS_IDENTITY => &["Id", "S3CanonicalUserId"],
        CLOUDFRONT_CACHE_POLICY => &["Id", "LastModifiedTime"],
        CLOUDFRONT_ORIGIN_REQUEST_POLICY => &["Id", "LastModifiedTime"],
        // An Amazon AppStream 2.0 APP BLOCK and APPLICATION each publish the ARN that service
        // builds around their name — what either type's `Ref` returns as well — and the instant
        // it was created. An ENTITLEMENT publishes the two instants of its clock and nothing
        // else, there being no ARN for one.
        crate::state::provisioner::appstream_estate::APPSTREAM_APP_BLOCK
        | crate::state::provisioner::appstream_estate::APPSTREAM_APPLICATION => {
            &["Arn", "CreatedTime"]
        }
        crate::state::provisioner::appstream_estate::APPSTREAM_ENTITLEMENT => {
            &["CreatedTime", "LastModifiedTime"]
        }
        // A USER publishes the ARN Amazon AppStream 2.0 built for the pool identity — the same
        // string that service's own `DescribeUsers` answers for the user. Its `Ref` is the
        // `(UserName, AuthenticationType)` pair it is keyed by, so the ARN is a value the user
        // HAS rather than the handle it is addressed by.
        crate::state::provisioner::appstream_estate::APPSTREAM_USER => &["Arn"],
        CLOUDFRONT_RESPONSE_HEADERS_POLICY => &["Id", "LastModifiedTime"],
        // A function publishes the ARN a cache behaviour names it by — under the two spellings
        // the type carries it — and the stage it is in.
        CLOUDFRONT_FUNCTION => &["FunctionARN", "FunctionMetadata.FunctionARN", "Stage"],
        // A public key and a key group each publish the id CloudFront minted for them beside
        // the instant that service reports for the resource.
        CLOUDFRONT_PUBLIC_KEY => &["CreatedTime", "Id"],
        CLOUDFRONT_KEY_GROUP => &["Id", "LastModifiedTime"],
        // A key value store publishes the ARN that identifies it, the id inside that ARN and
        // the status CloudFront reports it in.
        CLOUDFRONT_KEY_VALUE_STORE => &["Arn", "Id", "Status"],
        // A connection function publishes the ARN CloudFront built for it, the id its own
        // publish, update and delete take, and that service's report of the function.
        CLOUDFRONT_CONNECTION_FUNCTION => &[
            "ConnectionFunctionArn",
            "CreatedTime",
            "Id",
            "LastModifiedTime",
            "Stage",
            "Status",
        ],
        // A connection group publishes its ARN, its id, the routing endpoint CloudFront
        // assigned it and that service's report of the group.
        CLOUDFRONT_CONNECTION_GROUP => &[
            "Arn",
            "CreatedTime",
            "Id",
            "IsDefault",
            "LastModifiedTime",
            "RoutingEndpoint",
            "Status",
        ],
        // A VPC origin publishes the ARN and the id CloudFront minted for it, the status that
        // service reports it in and the two instants of its own clock.
        CLOUDFRONT_VPC_ORIGIN => &["Arn", "CreatedTime", "Id", "LastModifiedTime", "Status"],
        // A real-time log configuration publishes the ARN CloudFront minted for it, which is
        // also what its `Ref` returns: the type declares the configuration's name, its
        // sampling rate, its fields and its endpoints, and the ARN is the one read-only value
        // beside them.
        CLOUDFRONT_REALTIME_LOG_CONFIG => &["Arn"],
        // A trust store publishes the ARN and the id CloudFront minted for it, the status that
        // service reports it in, the instant it last changed and the number of CA certificates
        // the bundle it was built from holds — the members of that service's own trust store a
        // declaration does not state, each of which only the service that read the bundle can
        // report.
        CLOUDFRONT_TRUST_STORE => &[
            "Arn",
            "Id",
            "LastModifiedTime",
            "NumberOfCaCertificates",
            "Status",
        ],
        APIGATEWAY_REST_API => &["RestApiId", "RootResourceId"],
        APIGATEWAY_RESOURCE => &["ResourceId"],
        // The AppSync types' own half of the catalogue, beside their return values.
        APPSYNC_GRAPHQL_API
        | APPSYNC_GRAPHQL_SCHEMA
        | APPSYNC_DATA_SOURCE
        | APPSYNC_RESOLVER
        | APPSYNC_FUNCTION_CONFIGURATION
        | APPSYNC_API_KEY
        | APPSYNC_API_CACHE
        | APPSYNC_TYPE
        | APPSYNC_API
        | APPSYNC_CHANNEL_NAMESPACE
        | APPSYNC_SOURCE_API_ASSOCIATION => appsync::published_attributes(resource_type),
        // The AWS Cloud Map types' own half of the catalogue, beside their return values.
        SERVICEDISCOVERY_HTTP_NAMESPACE
        | SERVICEDISCOVERY_PUBLIC_DNS_NAMESPACE
        | SERVICEDISCOVERY_PRIVATE_DNS_NAMESPACE
        | SERVICEDISCOVERY_SERVICE
        | SERVICEDISCOVERY_INSTANCE => service_discovery::published_attributes(resource_type),
        APIGATEWAY_DEPLOYMENT => &["DeploymentId"],
        APIGATEWAY_API_KEY => &["APIKeyId"],
        APIGATEWAY_AUTHORIZER => &["AuthorizerId"],
        APIGATEWAY_REQUEST_VALIDATOR => &["RequestValidatorId"],
        APIGATEWAY_CLIENT_CERTIFICATE => &["ClientCertificateId"],
        APIGATEWAY_ACCOUNT | APIGATEWAY_USAGE_PLAN | APIGATEWAY_USAGE_PLAN_KEY => &["Id"],
        APIGATEWAYV2_API => &["ApiEndpoint", "ApiId", "ExecuteApiArn"],
        APIGATEWAYV2_API_MAPPING => &["ApiMappingId"],
        // The VPC link of the account publishes the one id API Gateway v2 mints for it, which
        // these naming rules compute a stand-in for before the link exists.
        APIGATEWAYV2_VPC_LINK => {
            &[crate::state::provisioner::APIGATEWAYV2_VPC_LINK_ID_ATTRIBUTE]
        }
        APIGATEWAYV2_DOMAIN_NAME => &["DomainNameArn", "RegionalDomainName"],
        // A routing rule of such a domain name publishes the ARN API Gateway v2 built for it
        // and the id inside that ARN, both of which these naming rules compute a stand-in for
        // before the rule exists.
        APIGATEWAYV2_ROUTING_RULE => &[
            crate::state::provisioner::ROUTING_RULE_ARN_ATTRIBUTE,
            crate::state::provisioner::ROUTING_RULE_ID_ATTRIBUTE,
        ],
        // A portal product of the account publishes the id API Gateway v2 minted for it, the
        // ARN it built around that id and the instant it records the product was last changed
        // at, each of which these naming rules compute a stand-in for before the product
        // exists.
        crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT => &[
            crate::state::provisioner::PORTAL_PRODUCT_LAST_MODIFIED_ATTRIBUTE,
            crate::state::provisioner::PORTAL_PRODUCT_ARN_ATTRIBUTE,
            crate::state::provisioner::PORTAL_PRODUCT_ID_ATTRIBUTE,
        ],
        // The managed overrides of an api publish the resource's own id, which no service
        // assigns: they are values written onto resources API Gateway v2 owns, so the
        // identifier is the one these naming rules compute — the position the singleton
        // settings of the REST control plane are in.
        crate::state::provisioner::apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES => {
            &[crate::state::provisioner::MANAGED_OVERRIDES_ID_ATTRIBUTE]
        }
        GUARDDUTY_DETECTOR | GUARDDUTY_IP_SET => &["Id"],
        ROUTE53_HEALTH_CHECK => &["HealthCheckId"],
        ROUTE53_HOSTED_ZONE => &["Id"],
        ROUTE53_CIDR_COLLECTION => &["Arn", "Id"],
        ROUTE53_DELEGATION_SET => &["Id"],
        ROUTE53_TRAFFIC_POLICY => &["Id", "Type", "Version"],
        KMS_KEY => &["Arn", "KeyId"],
        MSK_CLUSTER | MSK_SERVERLESS_CLUSTER => &["Arn"],
        // A configuration publishes its ARN and the LATEST REVISION's number and creation
        // instant, each read under the nested name the type publishes it at. The revision's
        // DESCRIPTION is not among them, for the reason
        // [`MSK_CONFIGURATION_REVISION_DESCRIPTION`] records.
        MSK_CONFIGURATION => &[
            "Arn",
            MSK_CONFIGURATION_REVISION_CREATION_TIME,
            MSK_CONFIGURATION_REVISION_NUMBER,
        ],
        // A cluster policy publishes the one read-only property its schema states: the version
        // Amazon MSK holds the attached policy at. Its `Ref` is the cluster the policy is on,
        // which is the resource's identity rather than an attribute.
        MSK_CLUSTER_POLICY => &[MSK_CLUSTER_POLICY_CURRENT_VERSION],
        MQ_BROKER => MQ_BROKER_ATTRIBUTES,
        // An Amazon MQ configuration publishes the ARN and the id that service minted for it
        // beside the number of its LATEST revision.
        MQ_CONFIGURATION => &["Arn", "Id", MQ_CONFIGURATION_REVISION_ATTRIBUTE],
        EVENTS_RULE => &["Arn"],
        EVENTS_EVENT_BUS => EVENTS_EVENT_BUS_ATTRIBUTES,
        // The four other Amazon EventBridge types a stack really creates, each publishing what
        // its own "Return values" section names: a connection's ARN and the secret its
        // credentials live in, an api destination's ARN, an archive's ARN, and a global
        // endpoint's ARN beside the subdomain, address and state EventBridge reports for it.
        EVENTS_CONNECTION => EVENTS_CONNECTION_ATTRIBUTES,
        EVENTS_API_DESTINATION => EVENTS_API_DESTINATION_ATTRIBUTES,
        EVENTS_ARCHIVE => EVENTS_ARCHIVE_ATTRIBUTES,
        EVENTS_ENDPOINT => EVENTS_ENDPOINT_ATTRIBUTES,
        // A parameter publishes the `Arn` Systems Manager builds for it from the account, the
        // Region and its own name — the one property of a parameter no call of that service
        // takes and a read of it answers (`Parameter$ARN`), which is why its schema marks it
        // READ-ONLY ([`read_only_properties`]) — beside the two properties of it a read
        // answers: its `Type` and its `Value`. The others are ones its schema marks write-only
        // ([`write_only_properties`]) — the description, the pattern a value must match and the
        // tier it is stored in all travel to `PutParameter` and are answered by no attribute —
        // so a read naming one of them is a read of an attribute the type does not have.
        SSM_PARAMETER => &["Arn", "Type", "Value"],
        STEP_FUNCTIONS_ACTIVITY => &["Arn", "Name"],
        STEP_FUNCTIONS_STATE_MACHINE => &["Arn", "Name"],
        SCHEDULER_SCHEDULE_GROUP | SCHEDULER_SCHEDULE => &["Arn"],
        RESOURCE_GROUPS_GROUP => &["Arn"],
        // An application publishes its own ARN, under the member name that type's return values
        // section spells it with (`ApplicationARN`).
        APPLICATION_INSIGHTS_APPLICATION => &[APPLICATION_INSIGHTS_APPLICATION_ARN_ATTRIBUTE],
        // Each Amazon MemoryDB group publishes its own ARN, under the upper-case member
        // name that service's model spells it with (`ParameterGroup$ARN`,
        // `SubnetGroup$ARN`).
        MEMORYDB_PARAMETER_GROUP | MEMORYDB_SUBNET_GROUP => {
            &[crate::state::template::UPPER_CASE_ARN_ATTRIBUTE]
        }
        // Each AWS Elemental MediaConvert type publishes its own ARN, under the member name
        // that service's model spells it with (`Queue$Arn`, `JobTemplate$Arn`, `Preset$Arn`:
        // "an identifier for this resource that is unique within all of AWS").
        MEDIACONVERT_QUEUE | MEDIACONVERT_JOB_TEMPLATE | MEDIACONVERT_PRESET => &["Arn"],
        // An Amazon Athena capacity reservation publishes its own ARN, which is also the
        // type's primary identifier and what its `Ref` resolves to.
        crate::state::provisioning::athena_resources::ATHENA_CAPACITY_RESERVATION => &["Arn"],
        _ => &[],
    }
}
