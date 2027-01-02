// SPDX-License-Identifier: CC0-1.0

//! The per-type table itself: the one `match` over a declared resource type that answers what
//! `Ref` returns for a resource of it and what `Fn::GetAtt` reads off it.
//!
//! One file of [`super`]'s, split out of it so the table and the families of rows carried
//! beside it each stay inside the line bound this project holds a file to.

use super::*;
/// The Amazon AppIntegrations family's stand-in return values, carried in a file of their own
/// so that family's rows live together and this one stays inside the line bound this project
/// holds a file to.
mod appintegrations;
use appintegrations::*;
/// The Amazon Web Services Agent Registry family's stand-in return values, carried in a file of
/// their own for the same reason.
mod agent_registry;
use agent_registry::*;
/// The Amazon Web Services DevOps Agent family's stand-in return values, carried in a file of
/// their own for the same reason.
mod devops_agent;
use devops_agent::*;
/// The AWS HealthImaging row, carried in a file of its own for the same reason.
mod health_imaging;
/// The Amazon CodeGuru Profiler row, carried in a file of its own for the same reason.
mod codeguru_profiler;
/// The two Amazon Kinesis Data Streams rows, carried in a file of their own for the same reason.
mod kinesis_streams;
/// The Amazon MQ broker row, carried in a file of its own for the same reason.
mod mq_resources;
// That type's own name and the forms its identity is built on, beside the arm that provisions
// the data store.
use crate::state::provisioner::health_imaging_datastores;
// The three DevOps Agent type names, under the module they live in beside the arms that
// provision each resource.
use crate::state::provisioner::devops_agent_resources;
/// The AWS CodeBuild and AWS CodePipeline rows, carried in a file of their own for the same
/// reason.
mod developer_tools;
/// The rows of the configurations the PRIVATE Amazon ECR registry itself holds, carried in a file
/// of their own for the same reason.
mod ecr_registry;
/// The `AWS::Lambda::Function` row, carried in a file of its own for the same reason: that type
/// publishes a COMPOSITE return value, whose members the row computes beside the function's ARN.
mod lambda_function;
/// The Amazon Braket row, carried in a file of its own for the same reason.
mod braket;
/// The Amazon Detective row, carried in a file of its own for the same reason.
mod detective;
/// The two Neptune Analytics rows — the graph and its snapshot — carried in a file of their own
/// for the same reason.
mod neptune_graph;
/// The AWS Support Authorization row, carried in a file of its own for the same reason.
mod support_authz;
/// The two IAM Identity Center identity-store rows, carried in a file of their own for the same
/// reason.
mod identity_store;
/// The two Amazon WorkSpaces rows, carried in a file of their own for the same reason.
mod workspaces;
/// The four Amazon Connect Cases rows, carried in a file of their own for the same reason.
mod cases_rows;
/// The ten AWS Elemental MediaConnect rows, carried in a file of their own for the same reason.
mod mediaconnect;

// The four Clean Rooms COLLABORATION-CONTENT type names, under a short alias: the rows they
// take live in a file of their own beside this one ([`super::cleanrooms_tables`]), whose own
// name would otherwise be read as the module rather than as the constants' home.
use crate::state::provisioner::cleanrooms_tables as content;
// The five other AWS HealthOmics type names, under a short alias: their rows live in a file of
// their own beside this one ([`super::omics_resources`]), whose own name would otherwise be read
// as the module rather than as the constants' home.
use crate::state::provisioner::omics_resources as omics;
// The AWS Serverless Application Repository type's own name and the one spelling of the ARN an
// application is published under, which live beside the arms that provision it.
use crate::state::provisioner::serverlessrepo_applications as sar;

/// What `Ref` returns for a resource of this type, and what `Fn::GetAtt` reads off it.
///
/// Source: the "Return values" section the AWS CloudFormation resource and property type
/// reference publishes for each type — `Ref` returns the topic ARN for
/// `AWS::SNS::Topic`, the queue URL for `AWS::SQS::Queue`, the bucket name for
/// `AWS::S3::Bucket`, and so on, with `Fn::GetAtt` reading the listed attributes. A type
/// this catalogue does not carry gets its physical NAME as its physical resource id,
/// which is what the majority of types return, and no attributes: `Fn::GetAtt` against it
/// yields no value rather than a guessed one.
///
/// An attribute whose documented return value is a LIST (an
/// `As2ServiceManagedEgressIpAddresses`, say) is not carried either: the attribute map is
/// string-valued, and reporting one element of a list as the whole of it would be worse
/// than reporting no value.
///
/// The whole declared resource is in scope, not just its type and name, because a few
/// published return values are functions of the resource's own properties — a DB
/// endpoint's port is the one the template declared, or the declared engine's default —
/// and those properties are evaluated through the template's intrinsics, which is what the
/// `scope` and the `budget` are for.
pub(crate) fn return_values(
    declared: &DeclaredResource,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> (String, BTreeMap<String, String>) {
    let region = scope.stack.region;
    let resource_type = declared.resource_type.as_str();
    let properties = &declared.properties;
    let mut attributes = BTreeMap::new();
    match resource_type {
        // The AWS CodeBuild and AWS CodePipeline rows — the report group, the project, the
        // pipeline and the webhook on one — each carried beside the rest of that family's naming
        // ([`developer_tools`]) rather than inline here.
        CODEBUILD_REPORT_GROUP => {
            developer_tools::report_group_return_values(region, name, attributes)
        }
        CODEBUILD_PROJECT => developer_tools::project_return_values(region, name, attributes),
        CODEPIPELINE_PIPELINE => developer_tools::pipeline_return_values(region, name, attributes),
        CODEPIPELINE_WEBHOOK => developer_tools::webhook_return_values(name, attributes),
        // "Ref returns the topic ARN"; Fn::GetAtt: TopicArn, TopicName. This is the type
        // `super::provisioning` creates in Amazon SNS itself, which then answers with the
        // topic's own ARN — the same ARN this computes, since both are built from the one
        // account id this emulator mints and the topic's name, which is how SNS keys a
        // topic (`topic_arn` in its own state module).
        SNS_TOPIC => {
            let arn = ::emulator_server::emulator_arn("sns", region, name);
            attributes.insert("TopicArn".to_string(), arn.clone());
            attributes.insert("TopicName".to_string(), name.to_string());
            (arn, attributes)
        }
        // "Ref returns the queue URL"; Fn::GetAtt: Arn, QueueName, QueueUrl. This is the
        // type `super::provisioning` creates in Amazon SQS itself, which then reports the
        // queue's own url back over the `QueueUrl` attribute — the same url this computes,
        // since both are built from the one account id and the queue's name.
        SQS_QUEUE => {
            let url = format!(
                "https://sqs.{region}.{URL_SUFFIX}/{}/{name}",
                ::emulator_server::emulator_account_id()
            );
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("sqs", region, name),
            );
            attributes.insert("QueueName".to_string(), name.to_string());
            attributes.insert("QueueUrl".to_string(), url.clone());
            (url, attributes)
        }
        // "Ref returns the ARN of the activity"; Fn::GetAtt: Arn, Name. This is the type
        // `super::provisioning` creates in AWS Step Functions itself, which then answers
        // with the activity's own ARN — the same ARN this computes, since both are built
        // from the one account id this emulator mints and the activity's name, which is how
        // Step Functions keys an activity (`activity_arn` in its own state module). The ARN
        // namespace is that model's `arnNamespace`, `states`, not its CloudFormation name.
        STEP_FUNCTIONS_ACTIVITY => {
            let arn = ::emulator_server::emulator_arn(
                STEP_FUNCTIONS_ARN_NAMESPACE,
                region,
                &format!("activity:{name}"),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert("Name".to_string(), name.to_string());
            (arn, attributes)
        }
        // "Ref returns the ARN of the state machine"; Fn::GetAtt: Arn, Name. This is the
        // type `super::provisioning` creates in AWS Step Functions itself, which then answers
        // with the machine's own ARN — the same ARN this computes, since both are built from
        // the one account id this emulator mints and the machine's name, which is how Step
        // Functions keys a state machine (`state_machine_arn` in its own state module). The
        // name is the declared `StateMachineName` where the template states one, as it is for
        // every type whose name is a property, and the generated one otherwise.
        STEP_FUNCTIONS_STATE_MACHINE => {
            let declared = properties
                .get("StateMachineName")
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|declared| !declared.is_empty());
            let machine = declared.unwrap_or_else(|| name.to_string());
            let arn = ::emulator_server::emulator_arn(
                STEP_FUNCTIONS_ARN_NAMESPACE,
                region,
                &format!("stateMachine:{machine}"),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert("Name".to_string(), machine);
            (arn, attributes)
        }
        // The Amazon SageMaker AI family's rows, which live beside each other
        // ([`sagemaker_identities`]) rather than inline here: the five types that control plane
        // holds the resources of, each publishing the ARN its `Ref` returns and the one
        // attribute carrying the resource's NAME, and the three STUDIO types, each publishing
        // the handle its own create answers with.
        sagemaker::SAGEMAKER_MODEL
        | sagemaker::SAGEMAKER_ENDPOINT_CONFIG
        | sagemaker::SAGEMAKER_ENDPOINT
        | sagemaker::SAGEMAKER_NOTEBOOK_INSTANCE
        | sagemaker::SAGEMAKER_NOTEBOOK_INSTANCE_LIFECYCLE_CONFIG
        | crate::state::provisioning::sagemaker_image::SAGEMAKER_IMAGE
        | crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN
        | crate::state::provisioning::sagemaker_studio::SAGEMAKER_USER_PROFILE
        | crate::state::provisioning::sagemaker_studio::SAGEMAKER_SPACE => {
            sagemaker_identities::sagemaker_return_values(resource_type, region, name, attributes)
        }
        // ...and the fourteen ENTITIES of that same control plane, which answer the same pair
        // through one row of that file: the ARN their `Ref` returns, and the attribute carrying
        // the resource's own NAME.
        other if sagemaker_identities::names_an_entity(other) => {
            sagemaker_identities::sagemaker_entity_return_values(other, region, name, attributes)
        }
        // "Ref returns the user pool ID"; Fn::GetAtt: Arn
        // ("arn:aws:cognito-idp:us-east-1:123412341234:userpool/us-east-1_123412341"),
        // ProviderName ("The provider name of the Amazon Cognito user pool") and
        // ProviderURL ("The URL of the provider of the Amazon Cognito user pool"). The
        // provider name is the pool's endpoint host and its identity
        // (`cognito-idp.<region>.amazonaws.com/<user pool id>`) — the name an identity
        // pool's `CognitoIdentityProviders`, a principal-tag mapping's
        // `IdentityProviderName` and a `Logins` entry all name the pool by — and the
        // provider URL is that same host and identity as an `https` URL, which is the
        // issuer an OpenID relying party reads. Both are built from the resource's OWN
        // identity, so whatever a `Ref` to the pool answers, the provider the pool
        // publishes names that same pool; making that identity the id the owning service
        // mints is the business of the open issue on service-assigned physical ids
        // (`20261023T114649Z-cloudformation-outputs-carry-no-outputvalue-failed-resources-never`).
        // "Ref returns the Amazon Resource Name (ARN) of the domain"; Fn::GetAtt: Arn,
        // EncryptionKey, Name, Owner. This is the type `super::provisioning` creates in
        // CodeArtifact itself, which then answers with the domain's own ARN and owning account
        // — the same values this computes, since both are built from the one account id this
        // emulator mints and the domain's name, which is how CodeArtifact keys a domain
        // (`domain_arn` in that service's own state module).
        //
        // The ENCRYPTION KEY is the one published value that is not a function of the domain's
        // identity: "the key used to encrypt the domain" is the key the declaration names, and
        // for a declaration that names none it is the Amazon Web Services MANAGED key that
        // service encrypts the domain with — which only CodeArtifact can answer, so such a
        // declaration carries a stand-in until the create has reported it
        // ([`service_assigned_document`]).
        CODEARTIFACT_DOMAIN => {
            let arn = ::emulator_server::emulator_arn(
                CODEARTIFACT_ARN_NAMESPACE,
                region,
                &format!("domain/{name}"),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert("Name".to_string(), name.to_string());
            attributes.insert(
                "Owner".to_string(),
                ::emulator_server::emulator_account_id().to_string(),
            );
            let key = properties
                .get("EncryptionKey")
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_else(|| service_assigned_document(name, "EncryptionKey"));
            attributes.insert("EncryptionKey".to_string(), key);
            (arn, attributes)
        }
        // "Ref returns the Amazon Resource Name (ARN) of the repository"; Fn::GetAtt: Arn,
        // DomainOwner, Name. A repository ARN NESTS inside the domain that holds it
        // (`repository/<domain>/<name>`), so it is built on the domain the declaration's
        // `DomainName` names — a declaration that names none leaves the repository with
        // CloudFormation's own generated identity rather than an ARN built on a domain
        // nothing named, exactly as an index of no vector bucket does.
        CODEARTIFACT_REPOSITORY => {
            let domain = properties
                .get("DomainName")
                .and_then(|value| text(value, scope, 0, budget));
            attributes.insert(
                "DomainOwner".to_string(),
                ::emulator_server::emulator_account_id().to_string(),
            );
            attributes.insert("Name".to_string(), name.to_string());
            match domain {
                Some(domain) => {
                    let arn = ::emulator_server::emulator_arn(
                        CODEARTIFACT_ARN_NAMESPACE,
                        region,
                        &format!("repository/{domain}/{name}"),
                    );
                    attributes.insert("Arn".to_string(), arn.clone());
                    (arn, attributes)
                }
                None => (name.to_string(), attributes),
            }
        }
        // "Ref returns the user pool ID"; Fn::GetAtt: Arn, ProviderName, ProviderURL. Each of
        // the three is read off the IDENTITY in force ([`user_pool_attributes`]): the name
        // computed here until the pool's own create has answered, and the id Amazon Cognito
        // minted from then on ([`crate::state::provisioning::cognito_user_pool`] re-points
        // them, exactly as the physical id itself is re-pointed).
        COGNITO_USER_POOL => {
            attributes.extend(user_pool_attributes(region, name));
            (name.to_string(), attributes)
        }
        // "Ref returns the client ID"; Fn::GetAtt: ClientId — the id of the app client, which
        // is the resource's own IDENTITY and so the same value its `Ref` answers — and
        // ClientSecret, the secret Amazon Cognito generated for the client, which only
        // `CreateUserPoolClient`'s own answer carries, so what is computed for it here is the
        // stand-in a declaration is resolved against until that create has answered
        // ([`service_assigned_document`]).
        //
        // The id is published under the name the app client's own schema gives it, which the
        // uniform `Id`/`<Type>Id` convention does not produce for this type
        // (`UserPoolClientId` is what that convention spells): a read of it therefore has to
        // come from this arm, and it carries the identifier in force — the name computed here
        // until the create has answered, and the `ClientId` Amazon Cognito assigned from then
        // on ([`crate::state::provisioning::cognito_user_pool`] reports it beside the identity
        // itself, exactly as the pool's published attributes are re-pointed).
        COGNITO_USER_POOL_CLIENT => {
            attributes.insert("ClientId".to_string(), name.to_string());
            attributes.insert(
                "ClientSecret".to_string(),
                service_assigned_document(name, "ClientSecret"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the bucket name"; Fn::GetAtt: Arn, DomainName,
        // DualStackDomainName, RegionalDomainName, WebsiteURL — each one a DNS name S3
        // serves the bucket under, in the form that type's "Return values" section
        // publishes an example of, read through the ONE rule for those four values
        // (`crate::state::provisioner::s3_bucket_address_attributes`) so the value resolved
        // before the bucket exists and the one its create reports are the same address. An
        // Amazon S3 bucket ARN carries neither a region nor an account id
        // (`arn:aws:s3:::<bucket>`), read through the ONE spelling of that form beside those
        // addresses (`crate::state::provisioner::s3_bucket_arn`), so the attribute resolved
        // before the bucket exists and the one its READ MODEL reports are one value.
        S3_BUCKET => {
            attributes.insert(
                "Arn".to_string(),
                crate::state::provisioner::s3_bucket_arn(name),
            );
            attributes.extend(crate::state::provisioner::s3_bucket_address_attributes(
                region, name,
            ));
            (name.to_string(), attributes)
        }
        // "Ref returns the table bucket ARN": this type's primary identifier is its
        // `TableBucketARN`, which is also its one published `Fn::GetAtt` attribute — the
        // handle every S3 Tables operation on a table bucket takes
        // (`GetTableBucket$tableBucketARN`, an `@httpLabel` whose pattern is
        // `…:bucket/[a-z0-9_-]{3,63}`), so the identifier this type publishes is an ARN
        // rather than the declared name the sibling `AWS::S3::Bucket` publishes. It is the
        // type `super::provisioning` creates in Amazon S3 Tables itself, which then answers
        // with the bucket's own ARN — the same ARN this computes, since both are built from
        // the one account id this emulator mints and the bucket's name, which is how S3
        // Tables keys a table bucket (`table_bucket_arn` in that service's own state
        // module).
        S3TABLES_TABLE_BUCKET => {
            let arn = ::emulator_server::emulator_arn(
                S3TABLES_ARN_NAMESPACE,
                region,
                &format!("{S3TABLES_BUCKET_SEGMENT}{name}"),
            );
            attributes.insert(S3TABLES_TABLE_BUCKET_ARN_ATTRIBUTE.to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the table ARN", and that ARN NESTS inside the ARN of the table bucket
        // that holds the table (`bucket/<bucket>/table/<id>`), so it is resolved once that
        // bucket's identity is known ([`resolve_dependent_identities`]). Amazon S3 Tables
        // MINTS the id in it — a table keeps that id across a rename, so it is no function of
        // the table's name — and the version token and the warehouse location are that
        // service's to report as well: what is computed here is an ARN of the published shape
        // with a stand-in id derived from the resource's name, and a stand-in for each of the
        // other two. This is also the type `super::provisioning` creates in Amazon S3 Tables
        // itself, which reports the ARN, the token and the location IT answered — and THOSE,
        // not these, are what the stack reports for a table that service created.
        S3TABLES_TABLE => {
            let bucket = declared_table_bucket(properties, scope, budget);
            match bucket {
                Some(bucket) => {
                    let arn = ::emulator_server::emulator_arn(
                        S3TABLES_ARN_NAMESPACE,
                        region,
                        &format!(
                            "{S3TABLES_BUCKET_SEGMENT}{bucket}/{S3TABLES_TABLE_SEGMENT}{}",
                            generated_uuid(resource_type, name)
                        ),
                    );
                    attributes.insert(S3TABLES_TABLE_ARN_ATTRIBUTE.to_string(), arn.clone());
                    attributes.insert(
                        S3TABLES_TABLE_VERSION_TOKEN_ATTRIBUTE.to_string(),
                        service_assigned_document(
                            name,
                            S3TABLES_TABLE_VERSION_TOKEN_ATTRIBUTE,
                        ),
                    );
                    attributes.insert(
                        S3TABLES_TABLE_WAREHOUSE_LOCATION_ATTRIBUTE.to_string(),
                        service_assigned_document(
                            name,
                            S3TABLES_TABLE_WAREHOUSE_LOCATION_ATTRIBUTE,
                        ),
                    );
                    (arn, attributes)
                }
                None => (name.to_string(), attributes),
            }
        }
        // "Ref returns the vector bucket ARN": this type's primary identifier is its
        // `VectorBucketArn`, which is also its one published `Fn::GetAtt` attribute. It is
        // the type `super::provisioning` creates in Amazon S3 Vectors itself, which then
        // answers with the bucket's own ARN — the same ARN this computes, since both are
        // built from the one account id this emulator mints and the bucket's name, which is
        // how S3 Vectors keys a vector bucket (`bucket_arn` in that service's own state
        // module).
        S3VECTORS_VECTOR_BUCKET => {
            let arn = ::emulator_server::emulator_arn(
                S3VECTORS_ARN_NAMESPACE,
                region,
                &format!("{S3VECTORS_BUCKET_SEGMENT}{name}"),
            );
            attributes.insert("VectorBucketArn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the vector index ARN", and an index ARN NESTS inside the ARN of the
        // vector bucket that holds it (`bucket/<bucket>/index/<name>`), so it is resolved
        // once that bucket's identity is known ([`resolve_dependent_identities`]). The
        // declaration names the bucket the two ways S3 Vectors' own API addresses one — by
        // name or by ARN ([`declared_vector_bucket`]) — and one that names neither leaves
        // the index with CloudFormation's own generated identity rather than an ARN built
        // on a bucket nothing named.
        S3VECTORS_INDEX => {
            let bucket = declared_vector_bucket(properties, scope, budget);
            match bucket {
                Some(bucket) => {
                    let arn = ::emulator_server::emulator_arn(
                        S3VECTORS_ARN_NAMESPACE,
                        region,
                        &format!("{S3VECTORS_BUCKET_SEGMENT}{bucket}/index/{name}"),
                    );
                    attributes.insert("IndexArn".to_string(), arn.clone());
                    (arn, attributes)
                }
                None => (name.to_string(), attributes),
            }
        }
        // "Ref returns the distribution ID"; Fn::GetAtt: DomainName, Id. CloudFront
        // ASSIGNS both — the type has no name property for a template to set — so a
        // declaration reports identifiers of CLOUDFRONT's forms rather than
        // CloudFormation's `<stack>-<logical id>-<unique id>` name (the case
        // AWS::Transfer::Server and AWS::RUM::AppMonitor are in): an id is
        // [`cloudfront_assigned_id`] and the domain name
        // [`cloudfront_distribution_domain_name`].
        CLOUDFRONT_DISTRIBUTION => {
            let id = cloudfront_assigned_id(CLOUDFRONT_DISTRIBUTION_ID_SALT, name);
            attributes.insert("Id".to_string(), id.clone());
            attributes.insert(
                "DomainName".to_string(),
                cloudfront_distribution_domain_name(name),
            );
            (id, attributes)
        }
        // "Ref returns the origin access control's unique identifier"; Fn::GetAtt: Id.
        // Service-assigned in the same form a distribution id takes.
        CLOUDFRONT_ORIGIN_ACCESS_CONTROL => {
            let id = cloudfront_assigned_id(CLOUDFRONT_ORIGIN_ACCESS_CONTROL_ID_SALT, name);
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the CloudFront origin access identity"; Fn::GetAtt: Id,
        // S3CanonicalUserId. The id is service-assigned in the form
        // `CloudFrontOriginAccessIdentity$Id` documents ("for example, E74FTE3AJFJ256A"),
        // and the canonical user id is the one S3 knows the identity by, in the
        // [`S3_CANONICAL_USER_ID_HEX_CHARS`] lowercase hex characters S3 writes one in.
        CLOUDFRONT_ORIGIN_ACCESS_IDENTITY => {
            let id = cloudfront_assigned_id(CLOUDFRONT_ORIGIN_ACCESS_IDENTITY_ID_SALT, name);
            attributes.insert("Id".to_string(), id.clone());
            attributes.insert(
                "S3CanonicalUserId".to_string(),
                derived_digits(
                    CLOUDFRONT_S3_CANONICAL_USER_ID_SALT,
                    name,
                    S3_CANONICAL_USER_ID_HEX_CHARS,
                    Alphabet::Lower,
                ),
            );
            (id, attributes)
        }
        // "Ref returns the cache policy's unique identifier"; Fn::GetAtt: Id,
        // LastModifiedTime. CloudFront identifies each of its three policy kinds by a
        // UUID it mints, so that is what `Ref` and `Id` report. The policy this emulator
        // CREATES in CloudFront also publishes the instant that service last changed it,
        // which only that service can state: the stand-in says so, and the deployment replaces
        // it with what the create answered.
        CLOUDFRONT_CACHE_POLICY => {
            let id = generated_uuid(resource_type, name);
            attributes.insert("Id".to_string(), id.clone());
            attributes.insert(
                "LastModifiedTime".to_string(),
                service_assigned_document(name, "LastModifiedTime"),
            );
            (id, attributes)
        }
        // The other two policy kinds are identified the same way. Each of them is one this
        // emulator creates in CloudFront as well, so each publishes that service's own
        // `LastModifiedTime` beside its id — the instant only that service can state, which
        // the deployment replaces the stand-in with once the create has answered.
        CLOUDFRONT_ORIGIN_REQUEST_POLICY | CLOUDFRONT_RESPONSE_HEADERS_POLICY => {
            let id = generated_uuid(resource_type, name);
            attributes.insert("Id".to_string(), id.clone());
            attributes.insert(
                "LastModifiedTime".to_string(),
                service_assigned_document(name, "LastModifiedTime"),
            );
            (id, attributes)
        }
        // "Ref returns the function ARN"; Fn::GetAtt: FunctionARN,
        // FunctionMetadata.FunctionARN, Stage. The ARN is the one "a distribution's cache
        // behavior" names a published function by, built around the NAME the declaration gives
        // the function, and the type publishes it under both spellings. The STAGE the function
        // is in is CloudFront's to state.
        CLOUDFRONT_FUNCTION => {
            let arn = cloudfront_arn(&format!("function/{name}"));
            attributes.insert("FunctionARN".to_string(), arn.clone());
            attributes.insert("FunctionMetadata.FunctionARN".to_string(), arn.clone());
            attributes.insert(
                "Stage".to_string(),
                service_assigned_document(name, "Stage"),
            );
            (arn, attributes)
        }
        // "Ref returns the key group ID"; Fn::GetAtt: Id, LastModifiedTime. A key group is
        // identified by a UUID CloudFront mints, exactly as its policies are, and the instant
        // it was last changed is that service's to state.
        CLOUDFRONT_KEY_GROUP => {
            let id = generated_uuid(resource_type, name);
            attributes.insert("Id".to_string(), id.clone());
            attributes.insert(
                "LastModifiedTime".to_string(),
                service_assigned_document(name, "LastModifiedTime"),
            );
            (id, attributes)
        }
        // "Ref returns the public key ID"; Fn::GetAtt: Id, CreatedTime. CloudFront ASSIGNS the
        // id in the letter-and-13-characters form of that namespace
        // ([`cloudfront_public_key_id`]) — the type declares the key's name and its encoded
        // body, never its identifier — and the instant the key was uploaded is that service's
        // to state.
        CLOUDFRONT_PUBLIC_KEY => {
            let id = cloudfront_public_key_id(name);
            attributes.insert("Id".to_string(), id.clone());
            attributes.insert(
                "CreatedTime".to_string(),
                service_assigned_document(name, "CreatedTime"),
            );
            (id, attributes)
        }
        // "Ref returns the key value store NAME"; Fn::GetAtt: Arn, Id, Status. Every
        // control-plane call on a store takes that name (`DescribeKeyValueStore`,
        // `UpdateKeyValueStore` and `DeleteKeyValueStore` each bind `{Name}`), so the name the
        // declaration states IS the store's identity; the ARN — what the store's own data
        // plane takes as the `KvsARN` of every one of its routes — is built around the UUID
        // CloudFront mints and is published beside it, as is the `Status` only that service can
        // state.
        CLOUDFRONT_KEY_VALUE_STORE => {
            let id = generated_uuid(resource_type, name);
            attributes.insert(
                "Arn".to_string(),
                cloudfront_arn(&format!("key-value-store/{id}")),
            );
            attributes.insert("Id".to_string(), id);
            attributes.insert(
                "Status".to_string(),
                service_assigned_document(name, "Status"),
            );
            (name.to_string(), attributes)
        }
        // The three Amazon CloudFront EDGE-ENTITY types — the connection function, the
        // connection group and the VPC origin — whose rows live beside each other
        // ([`cloudfront_edge_rows`]) rather than inline here.
        CLOUDFRONT_CONNECTION_FUNCTION | CLOUDFRONT_CONNECTION_GROUP | CLOUDFRONT_VPC_ORIGIN => {
            cloudfront_edge_rows::cloudfront_edge_return_values(resource_type, name, attributes)
        }
        // The four Amazon AppStream 2.0 APPLICATION-and-IDENTITY estate types that publish a
        // read-only value — the app block and the application, each identified by the ARN that
        // service builds around their name, the entitlement, whose clock it reports, and the
        // user, whose own ARN only that service can produce — whose rows live beside each other
        // ([`appstream_estate`]) rather than inline here.
        other
            if matches!(
                crate::state::provisioner::appstream_estate::resource_of(other),
                Some(
                    crate::state::provisioner::appstream_estate::Resource::AppBlock
                        | crate::state::provisioner::appstream_estate::Resource::Application
                        | crate::state::provisioner::appstream_estate::Resource::Entitlement
                        | crate::state::provisioner::appstream_estate::Resource::User
                )
            ) =>
        {
            appstream_estate::appstream_estate_return_values(other, name, region, attributes)
        }
        // "Ref returns the real-time log config ARN"; Fn::GetAtt: Arn. The ARN is the one a
        // cache behaviour's `RealtimeLogConfigArn` names the configuration by, built around
        // the NAME the declaration gives it — which is how the owning service mints it, so
        // this is the same ARN that service answers with once the configuration exists.
        CLOUDFRONT_REALTIME_LOG_CONFIG => {
            let arn = cloudfront_arn(&format!(
                "{CLOUDFRONT_REALTIME_LOG_CONFIG_ARN_TYPE}/{name}"
            ));
            attributes.insert("Arn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the trust store ID"; Fn::GetAtt: Arn, Id, LastModifiedTime,
        // NumberOfCaCertificates, Status. CloudFront mints the id in its own
        // namespace-labelled entity form ([`cloudfront_trust_store_id`]) and builds the ARN
        // around it; a template declares the trust store's name and the CA certificates bundle
        // it is built from, never an identifier. The status, the instant and the certificate
        // count are that service's own report of the trust store — the count being a property
        // of the bundle's bytes, which only the service that read them can state.
        CLOUDFRONT_TRUST_STORE => {
            let id = cloudfront_trust_store_id(name);
            attributes.insert(
                "Arn".to_string(),
                cloudfront_arn(&format!("{CLOUDFRONT_TRUST_STORE_ARN_TYPE}/{id}")),
            );
            attributes.insert("Id".to_string(), id.clone());
            for attribute in ["LastModifiedTime", "NumberOfCaCertificates", "Status"] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (id, attributes)
        }
        // "Ref returns the RestApi ID"; Fn::GetAtt: RestApiId, RootResourceId. API Gateway
        // ASSIGNS both ids — a template names the API but not its identifier — in the form
        // [`api_gateway_assigned_id`] describes, and the root resource is a resource of the
        // API, so it carries an id of its own rather than the API's.
        APIGATEWAY_REST_API => {
            let id = api_gateway_assigned_id(APIGATEWAY_REST_API_ID_SALT, name);
            attributes.insert("RestApiId".to_string(), id.clone());
            attributes.insert(
                "RootResourceId".to_string(),
                api_gateway_assigned_id(APIGATEWAY_ROOT_RESOURCE_ID_SALT, name),
            );
            (id, attributes)
        }
        // "Ref returns the resource ID"; Fn::GetAtt: ResourceId.
        APIGATEWAY_RESOURCE => {
            let id = api_gateway_assigned_id(APIGATEWAY_RESOURCE_ID_SALT, name);
            attributes.insert("ResourceId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the deployment ID"; Fn::GetAtt: DeploymentId.
        APIGATEWAY_DEPLOYMENT => {
            let id = api_gateway_assigned_id(APIGATEWAY_DEPLOYMENT_ID_SALT, name);
            attributes.insert("DeploymentId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the API key ID"; Fn::GetAtt: APIKeyId. API Gateway ASSIGNS the id —
        // a template names the key but not its identifier — so the stand-in is of the form
        // [`api_gateway_assigned_id`] describes and is REPLACED by the id `CreateApiKey`
        // really minted, which is what [`identity_is_service_assigned`] names this type
        // for.
        APIGATEWAY_API_KEY => {
            let id = api_gateway_assigned_id(APIGATEWAY_API_KEY_ID_SALT, name);
            attributes.insert("APIKeyId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the authorizer ID"; Fn::GetAtt: AuthorizerId. The same
        // service-assigned shape, replaced by the id `CreateAuthorizer` mints.
        APIGATEWAY_AUTHORIZER => {
            let id = api_gateway_assigned_id(APIGATEWAY_AUTHORIZER_ID_SALT, name);
            attributes.insert("AuthorizerId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the ID for the account"; Fn::GetAtt: Id. The account settings are a
        // SINGLETON of the account and Region — `UpdateAccount` takes no identifier and
        // answers none — so the id a stack publishes for the resource is CloudFormation's
        // own, of the shape API Gateway writes an identifier in, and
        // [`identity_is_service_assigned`] does NOT name this type.
        APIGATEWAY_ACCOUNT => {
            let id = api_gateway_assigned_id(APIGATEWAY_ACCOUNT_ID_SALT, name);
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the request validator ID"; Fn::GetAtt: RequestValidatorId. The same
        // service-assigned shape, replaced by the id `CreateRequestValidator` mints.
        APIGATEWAY_REQUEST_VALIDATOR => {
            let id = api_gateway_assigned_id(APIGATEWAY_REQUEST_VALIDATOR_ID_SALT, name);
            attributes.insert("RequestValidatorId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the usage plan ID"; Fn::GetAtt: Id. The same service-assigned shape,
        // replaced by the id `CreateUsagePlan` mints.
        APIGATEWAY_USAGE_PLAN => {
            let id = api_gateway_assigned_id(APIGATEWAY_USAGE_PLAN_ID_SALT, name);
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the usage plan key ID"; Fn::GetAtt: Id. An association's own id is the
        // id of the API KEY it put in the plan, which only API Gateway produces, so the
        // stand-in takes the same shape and is replaced by what `CreateUsagePlanKey` answered.
        //
        // The identifier the RESOURCE is published under carries both halves of the pair every
        // call on an association takes — the key's id and the plan that holds it
        // ([`apigateway_usage_plan_key_identity`]) — so what `Ref` resolves to is a value a
        // client can address the association by, and the `Id` attribute the type publishes is
        // that same identifier rather than one half of it.
        APIGATEWAY_USAGE_PLAN_KEY => {
            let key_id = api_gateway_assigned_id(APIGATEWAY_USAGE_PLAN_KEY_ID_SALT, name);
            let usage_plan_id = properties
                .get(APIGATEWAY_USAGE_PLAN_ID_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|declared| !declared.is_empty())
                .unwrap_or_default();
            let identity = apigateway_usage_plan_key_identity(&key_id, &usage_plan_id);
            attributes.insert("Id".to_string(), identity.clone());
            (identity, attributes)
        }
        // A documentation SNAPSHOT publishes no `Fn::GetAtt` attribute either, and `Ref`
        // returns the identifier API Gateway addresses one by: the version it was created
        // under, inside the api that holds it
        // ([`apigateway_documentation_version_identity`]). The version is this resource's own
        // name, which the naming rules read off its declaration
        // ([`declared_name_property`]), and the api is a property the declaration states.
        APIGATEWAY_DOCUMENTATION_VERSION => {
            let api_id = properties
                .get(APIGATEWAY_REST_API_ID_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            if api_id.is_empty() {
                (name.to_string(), attributes)
            } else {
                (
                    apigateway_documentation_version_identity(name, &api_id),
                    attributes,
                )
            }
        }
        // A GatewayResponse publishes no `Fn::GetAtt` attribute, and `Ref` returns the
        // identifier API Gateway addresses one by: a customization of ONE response type of ONE
        // api, which `PutGatewayResponse`, `GetGatewayResponse` and `DeleteGatewayResponse`
        // each take as the `restApiId` and the `responseType` pair
        // ([`apigateway_gateway_response_identity`]). Both halves are properties the
        // declaration states, so the identifier is computed here and the create answers the
        // same value.
        APIGATEWAY_GATEWAY_RESPONSE => {
            let api_id = properties
                .get(APIGATEWAY_REST_API_ID_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            let response_type = properties
                .get(APIGATEWAY_RESPONSE_TYPE_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            if api_id.is_empty() || response_type.is_empty() {
                (name.to_string(), attributes)
            } else {
                (
                    apigateway_gateway_response_identity(&api_id, &response_type),
                    attributes,
                )
            }
        }
        // "Ref returns the VPC link ID"; Fn::GetAtt: VpcLinkId. API Gateway ASSIGNS the id —
        // a template names the link but not its identifier — so the stand-in takes the same
        // shape and is REPLACED by the id `CreateVpcLink` really minted, which is what
        // [`identity_is_service_assigned`] names this type for.
        APIGATEWAY_VPC_LINK => {
            let id = api_gateway_assigned_id(APIGATEWAY_VPC_LINK_ID_SALT, name);
            attributes.insert("VpcLinkId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the client certificate ID"; Fn::GetAtt: ClientCertificateId. API
        // Gateway MINTS the id — a template declares the certificate's description but not its
        // identifier, and only that service can issue the certificate the id names — so the
        // stand-in takes the same shape and is REPLACED by the id
        // `GenerateClientCertificate` really minted, which is what
        // [`identity_is_service_assigned`] names this type for.
        APIGATEWAY_CLIENT_CERTIFICATE => {
            let id = api_gateway_assigned_id(APIGATEWAY_CLIENT_CERTIFICATE_ID_SALT, name);
            attributes.insert("ClientCertificateId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the API ID"; Fn::GetAtt: ApiEndpoint ("The default endpoint for an
        // API"), ApiId and ExecuteApiArn — the api's own identity, the endpoint it is
        // invoked on and the ARN of that invoke surface, every one of them a value only API
        // Gateway v2 produces. API Gateway v2 ASSIGNS the id — a template names the api but
        // not its identifier — so the id is of the form [`api_gateway_assigned_id`]
        // describes, the endpoint is the `{api-id}.execute-api.{region}.amazonaws.com` host
        // `Api$ApiEndpoint` documents under the scheme the declared `ProtocolType` speaks,
        // and the ARN is that id's own `execute-api` resource. All three are REPLACED by the
        // ones built from the id that service really minted once the resource is created
        // there ([`super::provisioner`]), which is what [`identity_is_service_assigned`]
        // names this type for.
        APIGATEWAYV2_API => {
            let id = api_gateway_assigned_id(APIGATEWAYV2_API_ID_SALT, name);
            attributes.insert(
                "ApiEndpoint".to_string(),
                apigatewayv2_api_endpoint(&id, region, properties, scope, budget),
            );
            attributes.insert("ApiId".to_string(), id.clone());
            attributes.insert(
                "ExecuteApiArn".to_string(),
                apigatewayv2_execute_api_arn(&id, region),
            );
            (id, attributes)
        }
        // "Ref returns the VPC link ID"; Fn::GetAtt: VpcLinkId. API Gateway v2 ASSIGNS the id
        // — a template names the link, its subnets and its security groups but not its
        // identifier — so the stand-in takes the same shape and is REPLACED by the id
        // `CreateVpcLink` really minted, which is what [`identity_is_service_assigned`] names
        // this type for.
        APIGATEWAYV2_VPC_LINK => {
            let id = api_gateway_assigned_id(APIGATEWAYV2_VPC_LINK_ID_SALT, name);
            attributes.insert(
                crate::state::provisioner::APIGATEWAYV2_VPC_LINK_ID_ATTRIBUTE.to_string(),
                id.clone(),
            );
            (id, attributes)
        }
        // "Ref returns the portal product ARN" (the type's primary identifier); Fn::GetAtt:
        // PortalProductId, PortalProductArn, LastModified. API Gateway v2 MINTS the id — a
        // declaration states the product's display name, its description and its tags, never
        // its identifier — and builds the ARN around that id under this control plane's own
        // resource path (`/portalproducts/{id}`). So both are STAND-INS of those forms,
        // REPLACED by what `CreatePortalProduct` really answered, which is what
        // [`identity_is_service_assigned`] names this type for.
        crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT => {
            let id = api_gateway_assigned_id(APIGATEWAYV2_PORTAL_PRODUCT_ID_SALT, name);
            let arn = ::emulator_server::emulator_arn(
                APIGATEWAYV2_ARN_NAMESPACE,
                region,
                &format!("/portalproducts/{id}"),
            );
            attributes.insert(
                crate::state::provisioner::PORTAL_PRODUCT_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            attributes.insert(
                crate::state::provisioner::PORTAL_PRODUCT_ID_ATTRIBUTE.to_string(),
                id,
            );
            // The instant that service records for the product is its own clock's and no
            // naming rule's, so it stands in until the create answers it — the position every
            // attribute only the owning service can state is in.
            attributes.insert(
                crate::state::provisioner::PORTAL_PRODUCT_LAST_MODIFIED_ATTRIBUTE.to_string(),
                service_assigned_document(
                    name,
                    crate::state::provisioner::PORTAL_PRODUCT_LAST_MODIFIED_ATTRIBUTE,
                ),
            );
            (arn, attributes)
        }
        // "Ref returns the resource ID"; Fn::GetAtt: Id. The overrides are no resource of API
        // Gateway v2 — they are values written onto the stage, route and integration that
        // service manages for the api — so the resource is identified by the API it
        // configures: the `ApiId` its own declaration states, which is also the only
        // identifier its patches take. Recorded behaviour: a stack's `Ref` to such a resource
        // resolves to that api's id.
        crate::state::provisioner::apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES => {
            let api_id = properties
                .get(crate::state::provisioner::MANAGED_OVERRIDES_API_ID)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            attributes.insert(
                crate::state::provisioner::MANAGED_OVERRIDES_ID_ATTRIBUTE.to_string(),
                api_id.clone(),
            );
            (api_id, attributes)
        }
        // "Ref returns the API mapping ID"; Fn::GetAtt: ApiMappingId. The same
        // service-assigned shape, replaced by the id `CreateApiMapping` mints.
        APIGATEWAYV2_API_MAPPING => {
            let id = api_gateway_assigned_id(APIGATEWAYV2_API_MAPPING_ID_SALT, name);
            attributes.insert("ApiMappingId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the domain name"; Fn::GetAtt: DomainNameArn, RegionalDomainName,
        // RegionalHostedZoneId. The physical id is the domain name the template states
        // (the type's own identifier, read through [`declared_name_property`]); the ARN is
        // the one API Gateway names a custom domain by (its own REST path,
        // `/domainnames/{name}`, under the `apigateway` ARN namespace that service's model
        // declares), and the regional domain name is the
        // `d-{id}.execute-api.{region}.amazonaws.com` host a caller aliases their DNS
        // record to. `RegionalHostedZoneId` is NOT carried: it names a Route 53 zone this
        // emulator neither owns nor can look up, and an invented zone id is one a caller
        // could put in a real alias record.
        APIGATEWAYV2_DOMAIN_NAME => {
            attributes.insert(
                "DomainNameArn".to_string(),
                ::emulator_server::emulator_arn(
                    APIGATEWAYV2_ARN_NAMESPACE,
                    region,
                    &format!("/domainnames/{name}"),
                ),
            );
            attributes.insert(
                "RegionalDomainName".to_string(),
                apigatewayv2_regional_domain_name(name, region),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the routing rule ARN" (the type's primary identifier); Fn::GetAtt:
        // RoutingRuleArn, RoutingRuleId. API Gateway v2 MINTS the id — a declaration states
        // the domain the rule is on and the rule itself, never its identifier — and builds the
        // ARN around that id under the custom domain name the rule lives on
        // (`/domainnames/{name}/routingrules/{id}`, the resource path every routing-rule
        // operation is bound at). So both values here are STAND-INS of those forms, over the
        // domain name the declaration's own `DomainNameArn` names, which
        // `super::provisioning` re-points at what the create really answered
        // ([`identity_is_service_assigned`] names this type for it).
        APIGATEWAYV2_ROUTING_RULE => {
            let rule_id = api_gateway_assigned_id(APIGATEWAYV2_ROUTING_RULE_ID_SALT, name);
            let declared_domain = properties
                .get(crate::state::provisioner::ROUTING_RULE_DOMAIN_NAME_ARN)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            let domain_name =
                crate::state::provisioner::routing_rule_domain_name(&declared_domain).to_string();
            let arn = ::emulator_server::emulator_arn(
                APIGATEWAYV2_ARN_NAMESPACE,
                region,
                &format!("/domainnames/{domain_name}/routingrules/{rule_id}"),
            );
            attributes.insert(
                crate::state::provisioner::ROUTING_RULE_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            attributes.insert(
                crate::state::provisioner::ROUTING_RULE_ID_ATTRIBUTE.to_string(),
                rule_id,
            );
            (arn, attributes)
        }
        // "Ref returns the table name"; Fn::GetAtt: Arn, StreamArn. The stream's own ARN
        // nests inside the table's (`table/<name>/stream/<label>`) and its LABEL is "a
        // timestamp, in ISO 8601 format" the owning service writes when it creates the stream
        // — which no naming rule could compute — so what the rules give the resource is the
        // stand-in form of it, and the table's own create re-points the attribute at the ARN
        // Amazon DynamoDB answered ([`crate::state::provisioning`] re-points every attribute
        // the owning service reports differently). The attribute is published ONLY for a
        // table whose declaration enables a stream ("You must specify the StreamSpecification
        // property to use this attribute"): a table with no stream has no stream ARN, and a
        // declaration reading one reads an attribute that resource does not have.
        "AWS::DynamoDB::Table" => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("dynamodb", region, &format!("table/{name}")),
            );
            if stream_is_enabled(properties.get(DYNAMODB_STREAM_SPECIFICATION)) {
                let label = service_assigned_label(
                    DYNAMODB_STREAM_LABEL_SALT,
                    name,
                    DYNAMODB_STREAM_LABEL_DIGITS,
                );
                attributes.insert(
                    "StreamArn".to_string(),
                    ::emulator_server::emulator_arn(
                        "dynamodb",
                        region,
                        &format!("table/{name}/stream/{label}"),
                    ),
                );
            }
            (name.to_string(), attributes)
        }
        // "Ref returns the table name"; Fn::GetAtt: Arn, StreamArn, TableId. The same type
        // declared for a GROUP of Regions as the one above is for one, so the table ARN and
        // the stand-in stream ARN are computed the same way — the stack's own Region holds
        // the table the resource IS, and each replica's ARN is that Region's. `TableId` is
        // "unique identifier of the table" Amazon DynamoDB mints per regional table, which
        // no naming rule can compute: what the rules give the resource is a stand-in of that
        // member's own form, which the create re-points at the id that service answered.
        DYNAMODB_GLOBAL_TABLE => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("dynamodb", region, &format!("table/{name}")),
            );
            // A global table always HAS a stream: the recorded deployment of this type
            // reports one for every regional table of the group, whatever the declaration
            // states, so the attribute is published for every such resource — unlike the
            // single-table type above, whose stream exists only where a declaration enables
            // one.
            let label = service_assigned_label(
                DYNAMODB_STREAM_LABEL_SALT,
                name,
                DYNAMODB_STREAM_LABEL_DIGITS,
            );
            attributes.insert(
                "StreamArn".to_string(),
                ::emulator_server::emulator_arn(
                    "dynamodb",
                    region,
                    &format!("table/{name}/stream/{label}"),
                ),
            );
            attributes.insert("TableId".to_string(), generated_uuid(resource_type, name));
            (name.to_string(), attributes)
        }
        // "Ref returns the function name"; Fn::GetAtt: Arn and the two members of the composite
        // `SnapStartResponse`, carried beside the rest of that row ([`lambda_function`]).
        "AWS::Lambda::Function" => {
            lambda_function::function_return_values(region, name, properties, attributes)
        }
        // "Ref returns the ARN of the function version"; Fn::GetAtt: FunctionArn, Version.
        // Both carry the version NUMBER, which is AWS Lambda's to allocate — "each time you
        // publish a version, Lambda increments the version number" — so neither can be
        // computed from the template: what this gives the resource is the stand-in the
        // publish then replaces, under the identifier CloudFormation computed for it
        // ([`identity_is_service_assigned`] names the type, and
        // [`crate::state::provisioning`] re-points the id and the attribute together).
        LAMBDA_VERSION => {
            match lambda_function_arn(properties, scope, budget, region) {
                Some(function_arn) => {
                    let arn = format!("{function_arn}:{name}");
                    attributes.insert("FunctionArn".to_string(), arn.clone());
                    attributes.insert("Version".to_string(), name.to_string());
                    (arn, attributes)
                }
                // A declaration naming no function leaves the version with
                // CloudFormation's own generated identity rather than an ARN built on a
                // value that is not one.
                None => (name.to_string(), attributes),
            }
        }
        // "Ref returns the alias ARN"; Fn::GetAtt: AliasArn. An alias's ARN is the FUNCTION's
        // own qualified by the alias name ("arn:aws:lambda:us-west-2:123456789012:function:
        // my-function:BLUE"), so it is resolved once the function the declaration names has
        // an identity ([`resolve_dependent_identities`]) — and it is the ARN `CreateAlias`
        // answers, since both are built from the one account id this emulator mints, the
        // function's name and the alias's.
        LAMBDA_ALIAS => {
            match lambda_function_arn(properties, scope, budget, region) {
                Some(function_arn) => {
                    let arn = format!("{function_arn}:{name}");
                    attributes.insert("AliasArn".to_string(), arn.clone());
                    (arn, attributes)
                }
                None => (name.to_string(), attributes),
            }
        }
        // "Ref returns the log group name"; Fn::GetAtt: Arn. A CloudWatch Logs log-group
        // ARN ends in `:*` ("such as
        // arn:aws:logs:us-east-1:123456789012:log-group:/mystack-testgroup-12ABC1AB12A1:*").
        "AWS::Logs::LogGroup" => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    "logs",
                    region,
                    &format!("log-group:{name}:*"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the Amazon Resource Name (ARN) of the server"; Fn::GetAtt: Arn,
        // ServerId ("the service-assigned ID of the server that is created") and the
        // list-valued As2ServiceManagedEgressIpAddresses, which is not carried. The
        // template names no server — AWS::Transfer::Server has no name property — so the
        // id is the service-assigned `s-` + 17 hexadecimal form.
        TRANSFER_SERVER => {
            let server_id = generated_service_id("s", name, TRANSFER_ID_HEX_DIGITS);
            let arn =
                ::emulator_server::emulator_arn("transfer", region, &format!("server/{server_id}"));
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert("ServerId".to_string(), server_id);
            (arn, attributes)
        }
        // The four AWS Transfer Family resources beside the server ([`transfer_identities`]):
        // "Ref returns" the identifier that service ASSIGNED each of them, which `Fn::GetAtt`
        // reads as its own `<Resource>Id` attribute beside the ARN built around it.
        transfer::TRANSFER_CERTIFICATE
        | transfer::TRANSFER_PROFILE
        | transfer::TRANSFER_WORKFLOW
        | transfer::TRANSFER_CONNECTOR => {
            transfer_identities::row(resource_type, name, region, attributes)
        }
        // "Ref returns the AWS::IAM::AccessKey resource's access key ID"; Fn::GetAtt:
        // SecretAccessKey — "the secret access key for the specified AWS::IAM::AccessKey
        // resource". IAM MINTS both: `CreateAccessKey` takes no identifier and answers the
        // key id and the secret it generated, and the secret "is returned only in response
        // to CreateAccessKey", so neither is a value these naming rules can compute. The
        // identifier a declaration reports until that create answers is the name
        // CloudFormation generated for the resource ([`identity_is_service_assigned`] names
        // the type, so [`super::provisioning::reconcile`] adopts the minted id over it), and
        // the secret is a stand-in that same walk re-points at what IAM answered — never an
        // invented credential.
        IAM_ACCESS_KEY => {
            attributes.insert(
                "SecretAccessKey".to_string(),
                service_assigned_document(name, "SecretAccessKey"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the role name"; Fn::GetAtt: Arn. IAM is a global service, so its
        // ARNs carry no region.
        "AWS::IAM::Role" => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("iam", "", &format!("role/{name}")),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the rule name"; Fn::GetAtt: Arn. An EventBridge rule ARN names the
        // bus the rule is bound to unless that is the account's `default` bus
        // (`arn:aws:events:<region>:<account>:rule/[<bus>/]<name>`), which is the form the
        // `events` service mints for the rule this stack provisions.
        EVENTS_RULE => {
            let bus = properties
                .get("EventBusName")
                .and_then(|value| text(value, scope, 0, budget))
                .map(|bus| event_bus_name(&bus))
                .filter(|bus| !bus.is_empty() && bus != DEFAULT_EVENT_BUS)
                .map(|bus| format!("{bus}/"))
                .unwrap_or_default();
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("events", region, &format!("rule/{bus}{name}")),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the event bus name"; Fn::GetAtt: Arn, Name
        // ([`EVENTS_EVENT_BUS_ATTRIBUTES`]).
        EVENTS_EVENT_BUS => (name.to_string(), event_bus_attributes(region, name)),
        // "Ref returns the connection name"; Fn::GetAtt: Arn, SecretArn — both EventBridge's
        // own to produce ([`EVENTS_CONNECTION_ATTRIBUTES`]), so both stand in until
        // `super::provisioning` has reported what that service answered.
        EVENTS_CONNECTION => (name.to_string(), connection_attributes(name)),
        // "Ref returns the API destination name"; Fn::GetAtt: Arn, which carries the
        // identifier that service mints beneath the name, so it stands in the same way.
        EVENTS_API_DESTINATION => (name.to_string(), api_destination_attributes(name)),
        // "Ref returns the archive name"; Fn::GetAtt: Arn — built from the Region and the
        // archive's own name, which is the ARN EventBridge mints for it.
        EVENTS_ARCHIVE => (name.to_string(), archive_attributes(region, name)),
        // "Ref returns the endpoint name"; Fn::GetAtt: Arn, EndpointId, EndpointUrl, State
        // ([`EVENTS_ENDPOINT_ATTRIBUTES`]).
        EVENTS_ENDPOINT => (name.to_string(), endpoint_attributes(region, name)),
        // "Ref returns the name of the parameter"; Fn::GetAtt: Arn, Type, Value. The ARN is the
        // one Parameter Store itself builds for a parameter of this name — the same ARN its own
        // read answers (`parameter_arn` in that service's state module): the account and Region
        // this emulator mints under, and the name after the `parameter/` path, which a
        // hierarchical name keeps in full without the leading separator it is written with. The
        // other two are the properties of a parameter a read answers; the rest a declaration may
        // carry are members the type's schema marks WRITE-ONLY
        // ([`crate::state::template::write_only_properties`]): its description, its allowed
        // pattern and its tier each travel to `PutParameter` and are an attribute of nothing,
        // so a read of one can never resolve.
        SSM_PARAMETER => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    SSM_ARN_NAMESPACE,
                    region,
                    &format!(
                        "{SSM_PARAMETER_ARN_PATH}{}",
                        name.strip_prefix('/').unwrap_or(name)
                    ),
                ),
            );
            for attribute in ["Type", "Value"] {
                if let Some(declared) = properties
                    .get(attribute)
                    .and_then(|value| text(value, scope, 0, budget))
                {
                    attributes.insert(attribute.to_string(), declared);
                }
            }
            (name.to_string(), attributes)
        }
        // "Ref returns the policy id"; Fn::GetAtt: PolicyHash, PolicyId — the two values
        // Systems Manager computes for a stored policy. That service MINTS both: the id when
        // it stores the policy, and the hash per VERSION of it, so each stands in
        // ([`service_assigned_document`]) until `super::provisioning` has stored the policy and
        // re-pointed them at what that service really answered.
        crate::state::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY => {
            for attribute in
                crate::state::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY_ATTRIBUTES
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // "Ref returns the group name"; Fn::GetAtt: Arn. This is the type
        // `super::provisioning` creates in Resource Groups itself, which keys a group by its
        // name and mints the same ARN from the Region and that name (`group_arn` in its own
        // state module). The ARN namespace is that model's `arnNamespace`,
        // [`RESOURCE_GROUPS_ARN_NAMESPACE`], not the type's CloudFormation segment.
        RESOURCE_GROUPS_GROUP => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    RESOURCE_GROUPS_ARN_NAMESPACE,
                    region,
                    &format!("group/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the ApplicationARN"; Fn::GetAtt: ApplicationARN — the one value the type
        // publishes, and the handle a client names the application by. This is the type
        // `crate::state::provisioner` creates in Application Insights itself, which keys an
        // application by the RESOURCE GROUP it monitors, so the ARN is built from that group
        // rather than from a name of the resource's own: an application has no name property at
        // all. That service's own record of an application (`ApplicationInfo`) carries no ARN
        // member for a create to report back, and the ARN is a total function of the partition,
        // its namespace, the Region, the account and the group — so it is computed here, exactly
        // as a resource group's and a schedule group's are above. The namespace is that model's
        // `arnNamespace`, [`APPLICATION_INSIGHTS_ARN_NAMESPACE`], not the type's CloudFormation
        // segment.
        //
        // A declaration that states no group yet — one whose `ResourceGroupName` is a reference
        // this evaluation cannot resolve — publishes no ARN at all, and the resource keeps the
        // generated name as its stand-in identity until the group's own is known
        // ([`super::super::identity_depends_on_another_resource`]).
        APPLICATION_INSIGHTS_APPLICATION => {
            let Some(group) = properties
                .get(APPLICATION_INSIGHTS_RESOURCE_GROUP_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|group| !group.is_empty())
            else {
                return (name.to_string(), attributes);
            };
            let arn = ::emulator_server::emulator_arn(
                APPLICATION_INSIGHTS_ARN_NAMESPACE,
                region,
                &format!("{APPLICATION_INSIGHTS_APPLICATION_PATH}/{group}"),
            );
            attributes.insert(
                APPLICATION_INSIGHTS_APPLICATION_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // "Ref returns the schedule group name"; Fn::GetAtt: Arn (and the group's State,
        // CreationDate and LastModificationDate, which are EventBridge Scheduler's own to
        // decide and are not computed here). This is the type `super::provisioning`
        // creates in that service, which keys a group by its name and mints the same ARN
        // from the Region and that name (`schedule_group_arn` in its own state module).
        SCHEDULER_SCHEDULE_GROUP => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    SCHEDULER_ARN_NAMESPACE,
                    region,
                    &format!("schedule-group/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the schedule name"; Fn::GetAtt: Arn. A schedule ARN nests the
        // schedule inside the GROUP that holds it (`schedule/<group>/<name>`), and a
        // declaration naming no group is in the account's `default` group — the same ARN
        // EventBridge Scheduler mints for the schedule this stack provisions
        // (`schedule_arn` in its own state module).
        SCHEDULER_SCHEDULE => {
            let group = properties
                .get("GroupName")
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|group| !group.is_empty())
                .unwrap_or_else(|| DEFAULT_SCHEDULE_GROUP.to_string());
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    SCHEDULER_ARN_NAMESPACE,
                    region,
                    &format!("schedule/{group}/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the repository name"; Fn::GetAtt: Arn. Amazon ECR Public is a
        // partition-wide service, so the ARN carries no region — the same form the
        // `ecr-public` service mints for the repository this stack provisions, which is
        // what lets the two be compared.
        ECR_PUBLIC_REPOSITORY => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("ecr-public", "", &format!("repository/{name}")),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the delivery stream name"; Fn::GetAtt: Arn. This is the type
        // `super::provisioning` creates in Amazon Data Firehose itself, which then
        // reports the stream's own ARN back over this attribute.
        FIREHOSE_DELIVERY_STREAM => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    "firehose",
                    region,
                    &format!("deliverystream/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the stream name"; Fn::GetAtt: Arn. This is the type
        // `super::provisioning` creates in Amazon Kinesis Data Streams itself, which then
        // reports the stream's own ARN back over this attribute — the same ARN this
        // computes, since both are built from the one account id this emulator mints and
        // the stream's name, which is how that service keys a stream (`stream_arn` in its
        // own state module).
        KINESIS_STREAM => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("kinesis", region, &format!("stream/{name}")),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the repository name"; Fn::GetAtt: Arn, RepositoryUri. The URI is
        // the registry host of the account and Region plus the repository's name
        // ("The format is `aws_account_id.dkr.ecr.region.amazonaws.com/repository-name`"),
        // which is the form a client's own reference is written in. A repository this stack
        // PROVISIONS reports the URI Amazon ECR itself answered instead — the address that
        // registry announces for a push and a pull, read off the create
        // (`super::super::provisioner`) — so this stands in only until that call has run.
        ECR_REPOSITORY => {
            // "A repository name must start with a letter and can only contain lowercase
            // letters, numbers, hyphens, underscores, and forward slashes"
            // (`RepositoryName`'s pattern is lower case only), which is the character set
            // [`naming_rules`] already holds a GENERATED name to; a name the template
            // declared is reported exactly as it wrote it.
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("ecr", region, &format!("repository/{name}")),
            );
            attributes.insert(
                "RepositoryUri".to_string(),
                format!(
                    "{}.dkr.ecr.{region}.{URL_SUFFIX}/{name}",
                    ::emulator_server::emulator_account_id()
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the cluster name"; Fn::GetAtt: Arn. This is the type
        // `super::provisioning` creates in Amazon ECS itself, so the cluster a stack's
        // output names is one `ecs ListTasks` finds.
        ECS_CLUSTER => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("ecs", region, &format!("cluster/{name}")),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the name of the cluster"; Fn::GetAtt: Arn, CertificateAuthorityData,
        // ClusterSecurityGroupId, EncryptionConfigKeyArn, Endpoint, OpenIdConnectIssuerUrl.
        // This is the type `super::provisioning` creates in Amazon EKS itself, so the
        // cluster a stack's output names is one `eks describe-cluster` finds — and every
        // attribute but the ARN is a value only that service can produce (the API server's
        // endpoint, the cluster CA, the OIDC issuer, the security group it made for the
        // control plane), so each stands in until the create reports what EKS really
        // answered.
        EKS_CLUSTER => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(EKS_ARN_NAMESPACE, region, &format!("cluster/{name}")),
            );
            for attribute in [
                "CertificateAuthorityData",
                "ClusterSecurityGroupId",
                "EncryptionConfigKeyArn",
                "Endpoint",
                "OpenIdConnectIssuerUrl",
            ] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // "Ref returns the add-on name" / the node group's name; Fn::GetAtt: Arn. Both are
        // types `super::provisioning` creates in Amazon EKS itself, on the cluster the
        // declaration names, and the ARN each publishes carries an identifier only that
        // service draws (`addon/<cluster>/<add-on>/<id>`,
        // `nodegroup/<cluster>/<group>/<id>`), so it stands in until the create reports what
        // EKS really answered.
        EKS_ADDON | EKS_NODEGROUP => {
            attributes.insert(
                "Arn".to_string(),
                service_assigned_document(name, "Arn"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the capability ARN"; Fn::GetAtt: Arn, Status, Version. A third type
        // `super::provisioning` creates on a cluster in Amazon EKS itself, and every one of
        // those values is one only that service can produce — the ARN it minted, which carries
        // the identifier it drew for the capability, the status it brings the capability up
        // through and the version of the software it installed — so each stands in until the
        // create and the read that follows report what EKS really answered
        // ([`crate::state::provisioner::eks_capabilities`];
        // [`identity_is_service_assigned`] names this type for the ARN).
        crate::state::provisioner::eks_capabilities::EKS_CAPABILITY => {
            for attribute in ["Status", "Version"] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            let arn = service_assigned_document(name, "Arn");
            attributes.insert("Arn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the association ARN"; Fn::GetAtt: AssociationArn, AssociationId.
        // Amazon EKS ASSIGNS both — `CreatePodIdentityAssociation` takes the cluster, the
        // namespace, the service account and the role and answers the association it minted
        // — so a declaration reports a stand-in until `super::provisioning` has created the
        // association and reported the ARN and the id that service really assigned.
        EKS_POD_IDENTITY_ASSOCIATION => {
            let arn = ::emulator_server::emulator_arn(
                EKS_ARN_NAMESPACE,
                region,
                &format!("podidentityassociation/{name}"),
            );
            attributes.insert("AssociationArn".to_string(), arn.clone());
            attributes.insert(
                "AssociationId".to_string(),
                service_assigned_document(name, "AssociationId"),
            );
            (arn, attributes)
        }
        // The seven AWS Batch rows — the compute environment, the job queue, the job
        // definition revision, the service environment, the scheduling policy, the consumable
        // resource and the quota share — carried beside each other
        // ([`batch_identities`]): each publishes the ARN that service mints as its `Ref` and
        // as its one attribute, which is the identifier every later call of AWS Batch on the
        // resource takes.
        BATCH_COMPUTE_ENVIRONMENT
        | BATCH_JOB_QUEUE
        | BATCH_JOB_DEFINITION
        | BATCH_SERVICE_ENVIRONMENT
        | BATCH_SCHEDULING_POLICY
        | BATCH_CONSUMABLE_RESOURCE
        | BATCH_QUOTA_SHARE => batch_identities::batch_return_values(
            resource_type,
            region,
            name,
            properties,
            scope,
            budget,
            attributes,
        ),
        // "Ref returns the Amazon Resource Name (ARN) of the task definition";
        // Fn::GetAtt: TaskDefinitionArn.
        //
        // A task definition is identified by its FAMILY and a revision, not by a name
        // property ("the family and revision (family:revision)"), so the family is the
        // declared `Family` — evaluated through the template's intrinsics, as every
        // declared name is — and the revision is the FIRST one, which is the revision the
        // registration a stack declaring a family makes carries. A later registration of
        // the same family is numbered by Amazon ECS, and nothing here re-reads that
        // number.
        ECS_TASK_DEFINITION => {
            let family = properties
                .get("Family")
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_else(|| name.to_string());
            let arn = ::emulator_server::emulator_arn(
                "ecs",
                region,
                &format!("task-definition/{family}:{FIRST_TASK_DEFINITION_REVISION}"),
            );
            attributes.insert("TaskDefinitionArn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the ARN of the load balancer"; Fn::GetAtt: CanonicalHostedZoneID,
        // DNSName, LoadBalancerFullName, LoadBalancerName, SecurityGroups.
        //
        // This is the type `super::provisioning` creates in Elastic Load Balancing itself, so
        // the ARN a stack's output names is one that service really holds a load balancer
        // for, and the values only IT can produce stand in until its create has answered:
        // the hosted zone it publishes for the Region and the family, and the groups in front
        // of the load balancer — which for an Application Load Balancer a declaration names
        // none for are the default security group of its VPC. The ARN and the DNS name carry
        // an id that service ASSIGNS (`.../loadbalancer/app/<name>/<id>`,
        // `<name>-<id>.<region>.elb.amazonaws.com`, prefixed `internal-` for an internal
        // scheme), which is why those too are the create's to report and the values computed
        // here are only what a declaration is resolved against until then.
        ELB_LOAD_BALANCER => {
            let id = service_assigned_label(ELB_LOAD_BALANCER_ID_SALT, name, ELB_ID_HEX_DIGITS);
            let type_code = load_balancer_type_code(properties, scope, budget);
            let path = format!("{type_code}/{name}/{id}");
            let internal = properties
                .get("Scheme")
                .and_then(|value| text(value, scope, 0, budget))
                .as_deref()
                == Some(ELB_SCHEME_INTERNAL);
            let prefix = if internal { "internal-" } else { "" };
            attributes.insert(
                "CanonicalHostedZoneID".to_string(),
                service_assigned_document(name, "CanonicalHostedZoneID"),
            );
            attributes.insert(
                "DNSName".to_string(),
                format!("{prefix}{name}-{id}.{region}.elb.{URL_SUFFIX}"),
            );
            attributes.insert("LoadBalancerFullName".to_string(), path.clone());
            attributes.insert("LoadBalancerName".to_string(), name.to_string());
            attributes.insert(
                "SecurityGroups".to_string(),
                service_assigned_document(name, "SecurityGroups"),
            );
            (
                ::emulator_server::emulator_arn(
                    "elasticloadbalancing",
                    region,
                    &format!("loadbalancer/{path}"),
                ),
                attributes,
            )
        }
        // "Ref returns the ARN of the target group"; Fn::GetAtt: LoadBalancerArns,
        // TargetGroupArn, TargetGroupFullName, TargetGroupName. The full name is the ARN's own
        // resource path, `targetgroup/<name>/<id>`, with the same service-assigned id form,
        // and `LoadBalancerArns` — "the ARN of the load balancer that routes traffic to this
        // target group" — is a value only Elastic Load Balancing can produce, so it stands in
        // until that service has answered for the group `super::provisioning` creates there.
        ELB_TARGET_GROUP => {
            let id = service_assigned_label(ELB_TARGET_GROUP_ID_SALT, name, ELB_ID_HEX_DIGITS);
            let path = format!("targetgroup/{name}/{id}");
            let arn =
                ::emulator_server::emulator_arn("elasticloadbalancing", region, &path);
            attributes.insert(
                "LoadBalancerArns".to_string(),
                service_assigned_document(name, "LoadBalancerArns"),
            );
            attributes.insert("TargetGroupArn".to_string(), arn.clone());
            attributes.insert("TargetGroupFullName".to_string(), path);
            attributes.insert("TargetGroupName".to_string(), name.to_string());
            (arn, attributes)
        }
        // "Ref returns the ARN of the trust store"; Fn::GetAtt: NumberOfCaCertificates,
        // Status, TrustStoreArn. This is the type `super::provisioning` creates in Elastic
        // Load Balancing itself, so the ARN carries the same `truststore/<name>/<id>` form
        // that service mints — a stand-in until its create has answered — and the two values
        // only IT can produce stand in as well: the number of certificates it counted in the
        // bundle the declaration names, and the status it reports the trust store in while it
        // brings it up.
        ELB_TRUST_STORE => {
            let id = service_assigned_label(ELB_TRUST_STORE_ID_SALT, name, ELB_ID_HEX_DIGITS);
            let arn = ::emulator_server::emulator_arn(
                "elasticloadbalancing",
                region,
                &format!("{ELB_TRUST_STORE_SEGMENT}/{name}/{id}"),
            );
            attributes.insert(
                "NumberOfCaCertificates".to_string(),
                service_assigned_document(name, "NumberOfCaCertificates"),
            );
            attributes.insert(
                "Status".to_string(),
                service_assigned_document(name, "Status"),
            );
            attributes.insert("TrustStoreArn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the DBClusterIdentifier"; Fn::GetAtt: DBClusterArn,
        // DBClusterResourceId, Endpoint.Address, Endpoint.Port, MasterUserSecret.SecretArn,
        // ReadEndpoint.Address. The endpoints are the published Aurora forms,
        // `<identifier>.cluster-<label>` and `<identifier>.cluster-ro-<label>` under the
        // regional RDS suffix. The managed secret's ARN is a value only Amazon RDS can
        // produce — it mints the secret when the declaration turns ManageMasterUserPassword
        // on — so it stands in until that service has answered for the cluster.
        "AWS::RDS::DBCluster" => {
            let label = service_assigned_label(
                RDS_ENDPOINT_LABEL_SALT,
                name,
                RDS_ENDPOINT_LABEL_HEX_DIGITS,
            );
            attributes.insert(
                "DBClusterArn".to_string(),
                ::emulator_server::emulator_arn("rds", region, &format!("cluster:{name}")),
            );
            attributes.insert(
                "DBClusterResourceId".to_string(),
                generated_upper_resource_id("cluster", name, RDS_RESOURCE_ID_DIGITS),
            );
            attributes.insert(
                "Endpoint.Address".to_string(),
                format!("{name}.cluster-{label}.{region}.rds.{URL_SUFFIX}"),
            );
            if let Some(port) = database_port(properties, scope, budget) {
                attributes.insert("Endpoint.Port".to_string(), port);
            }
            attributes.insert(
                MASTER_USER_SECRET_ARN_ATTRIBUTE.to_string(),
                service_assigned_document(name, MASTER_USER_SECRET_ARN_ATTRIBUTE),
            );
            attributes.insert(
                "ReadEndpoint.Address".to_string(),
                format!("{name}.cluster-ro-{label}.{region}.rds.{URL_SUFFIX}"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the DBInstanceIdentifier"; Fn::GetAtt: DBInstanceArn, DbiResourceId,
        // Endpoint.Address, Endpoint.Port, MasterUserSecret.SecretArn (Endpoint.HostedZoneId
        // is a value AWS allocated per Region — nothing computes it — so it is left out
        // rather than invented). The managed secret's ARN stands in for the same reason the
        // DB cluster's does.
        "AWS::RDS::DBInstance" => {
            let label = service_assigned_label(
                RDS_ENDPOINT_LABEL_SALT,
                name,
                RDS_ENDPOINT_LABEL_HEX_DIGITS,
            );
            attributes.insert(
                "DBInstanceArn".to_string(),
                ::emulator_server::emulator_arn("rds", region, &format!("db:{name}")),
            );
            attributes.insert(
                "DbiResourceId".to_string(),
                generated_upper_resource_id("db", name, RDS_RESOURCE_ID_DIGITS),
            );
            attributes.insert(
                "Endpoint.Address".to_string(),
                format!("{name}.{label}.{region}.rds.{URL_SUFFIX}"),
            );
            if let Some(port) = database_port(properties, scope, budget) {
                attributes.insert("Endpoint.Port".to_string(), port);
            }
            attributes.insert(
                MASTER_USER_SECRET_ARN_ATTRIBUTE.to_string(),
                service_assigned_document(name, MASTER_USER_SECRET_ARN_ATTRIBUTE),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the DBClusterIdentifier"; Fn::GetAtt: ClusterResourceId, Endpoint,
        // Port, ReadEndpoint — the names this type publishes its two connection endpoints
        // and its port under are FLAT, where the Amazon RDS cluster above publishes members
        // of its read-only `Endpoint`/`ReadEndpoint` structures. The endpoints computed here
        // are the published Amazon DocumentDB forms, `<identifier>.cluster-<label>` and
        // `<identifier>.cluster-ro-<label>` under the regional DocumentDB suffix, and they
        // STAND IN only until the service that owns the cluster has answered for it: that
        // service serves such a cluster's document wire on a listener of its own, so the
        // address a client connects to is the one it publishes
        // ([`crate::state::provisioner::docdb_resources::db_cluster_ready_attributes`]
        // re-points all three at it).
        docdb_resources::DOCDB_DB_CLUSTER => {
            let label = service_assigned_label(
                RDS_ENDPOINT_LABEL_SALT,
                name,
                RDS_ENDPOINT_LABEL_HEX_DIGITS,
            );
            attributes.insert(
                "ClusterResourceId".to_string(),
                generated_upper_resource_id("cluster", name, RDS_RESOURCE_ID_DIGITS),
            );
            attributes.insert(
                "Endpoint".to_string(),
                format!("{name}.cluster-{label}.{region}.docdb.{URL_SUFFIX}"),
            );
            attributes.insert("Port".to_string(), docdb_port(properties, scope, budget));
            attributes.insert(
                "ReadEndpoint".to_string(),
                format!("{name}.cluster-ro-{label}.{region}.docdb.{URL_SUFFIX}"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the DBInstanceIdentifier"; Fn::GetAtt: Endpoint, Port — a member
        // instance's own connection endpoint, published flat for the reason the cluster's
        // are, and standing in the same way until that service has answered for the
        // instance.
        docdb_resources::DOCDB_DB_INSTANCE => {
            let label = service_assigned_label(
                RDS_ENDPOINT_LABEL_SALT,
                name,
                RDS_ENDPOINT_LABEL_HEX_DIGITS,
            );
            attributes.insert(
                "Endpoint".to_string(),
                format!("{name}.{label}.{region}.docdb.{URL_SUFFIX}"),
            );
            attributes.insert("Port".to_string(), docdb_port(properties, scope, budget));
            (name.to_string(), attributes)
        }
        // "Ref returns the DBClusterIdentifier"; Fn::GetAtt: ClusterResourceId, Endpoint,
        // Port, ReadEndpoint — published FLAT exactly as the Amazon DocumentDB cluster above
        // publishes them, and standing in the same way: the endpoints computed here are the
        // published Amazon Neptune forms, `<identifier>.cluster-<label>` and
        // `<identifier>.cluster-ro-<label>` under the regional Neptune suffix, until the
        // service that owns the cluster has answered for it — that service serves such a
        // cluster's graph wire itself, so the address a client connects to is the one it
        // publishes
        // ([`crate::state::provisioner::rds_published_endpoints::flat_db_cluster_endpoint_attributes`]
        // re-points all three at it).
        neptune_relational::NEPTUNE_DB_CLUSTER => {
            let label = service_assigned_label(
                RDS_ENDPOINT_LABEL_SALT,
                name,
                RDS_ENDPOINT_LABEL_HEX_DIGITS,
            );
            attributes.insert(
                "ClusterResourceId".to_string(),
                generated_upper_resource_id("cluster", name, RDS_RESOURCE_ID_DIGITS),
            );
            attributes.insert(
                "Endpoint".to_string(),
                format!("{name}.cluster-{label}.{region}.neptune.{URL_SUFFIX}"),
            );
            attributes.insert("Port".to_string(), neptune_port(properties, scope, budget));
            attributes.insert(
                "ReadEndpoint".to_string(),
                format!("{name}.cluster-ro-{label}.{region}.neptune.{URL_SUFFIX}"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the resource name", which is the `DBInstanceIdentifier`; Fn::GetAtt:
        // Endpoint, Port — a member instance's own connection endpoint and the port it accepts
        // connections on, published flat for the reason the cluster's are, and standing in the
        // same way until that service has answered for the instance
        // ([`crate::state::provisioner::neptune_relational::db_instance_ready_attributes`]
        // re-points both at it). The port stands in as the engine's documented default rather
        // than as anything the declaration states: an instance of this engine publishes no port
        // property, the port it is reached at being the CLUSTER's.
        neptune_relational::NEPTUNE_DB_INSTANCE => {
            let label = service_assigned_label(
                RDS_ENDPOINT_LABEL_SALT,
                name,
                RDS_ENDPOINT_LABEL_HEX_DIGITS,
            );
            attributes.insert(
                "Endpoint".to_string(),
                format!("{name}.{label}.{region}.neptune.{URL_SUFFIX}"),
            );
            attributes.insert(
                "Port".to_string(),
                neptune_relational::NEPTUNE_DEFAULT_PORT.to_string(),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the ARN of the secret"; Fn::GetAtt: Id, which is that same ARN. A
        // Secrets Manager secret ARN ends in a service-assigned six-character suffix
        // (`arn:aws:secretsmanager:<region>:<account>:secret:<name>-<suffix>`), so the
        // resource id is of THAT form rather than the name.
        SECRETSMANAGER_SECRET => {
            let suffix =
                service_assigned_label(SECRET_ARN_SUFFIX_SALT, name, SECRET_ARN_SUFFIX_CHARACTERS);
            let arn = ::emulator_server::emulator_arn(
                "secretsmanager",
                region,
                &format!("secret:{name}-{suffix}"),
            );
            attributes.insert("Id".to_string(), arn.clone());
            (arn, attributes)
        }
        // The Amazon EC2 VPC-network types ([`EC2_VPC`] and its siblings), each of which
        // publishes "Ref returns the ID of …" and one `Fn::GetAtt` attribute that IS that
        // id: a VPC's `VpcId`, a subnet's `SubnetId`, a security group's `GroupId`, an
        // internet gateway's `InternetGatewayId`, and the plain `Id` the types that publish
        // no narrower name carry. The id is the `<prefix>-` + 17 hexadecimal form Amazon
        // EC2 assigns, never the name CloudFormation computed, because EC2 takes no name on
        // any of these creates ([`ec2_network_identity`]).
        EC2_VPC => {
            let id = ec2_network_identity("vpc", "VpcId", name, &mut attributes);
            (id, attributes)
        }
        EC2_SUBNET => {
            let id = ec2_network_identity("subnet", "SubnetId", name, &mut attributes);
            (id, attributes)
        }
        EC2_SECURITY_GROUP => {
            let id = ec2_network_identity("sg", "GroupId", name, &mut attributes);
            (id, attributes)
        }
        EC2_INTERNET_GATEWAY => {
            let id = ec2_network_identity("igw", "InternetGatewayId", name, &mut attributes);
            (id, attributes)
        }
        EC2_ROUTE_TABLE => {
            let id = ec2_network_identity("rtb", "RouteTableId", name, &mut attributes);
            (id, attributes)
        }
        // An Elastic IP address, whose "Return values" section publishes BOTH halves of what
        // `AllocateAddress` answers: "AllocationId — the ID that represents the allocation of
        // the Elastic IP address" and "PublicIp — the Elastic IP address", the latter being
        // the same value "Ref returns the Elastic IP address" hands back. Only the allocation
        // id has a FORM a rule here can compute (Amazon EC2's own `eipalloc-` plus 17
        // hexadecimal characters); the address itself is this resource's physical id, so
        // `PublicIp` carries the identity's own stand-in, and both are re-pointed at what
        // that service really allocated once the create answers ([`super::provisioning`]).
        // `PublicIp` is published HERE rather than left to resolve to nothing because a
        // template reads it exactly as it reads the allocation id — the canonical Elastic IP
        // plus Route 53 A-record pattern feeds it into a record's `ResourceRecords` — and an
        // attribute the type publishes may not read as one its schema does not declare.
        EC2_EIP => {
            attributes.insert(
                "AllocationId".to_string(),
                generated_service_id("eipalloc", name, EC2_ID_HEX_DIGITS),
            );
            attributes.insert("PublicIp".to_string(), name.to_string());
            (name.to_string(), attributes)
        }
        EC2_NAT_GATEWAY => {
            let id = ec2_network_identity("nat", "NatGatewayId", name, &mut attributes);
            (id, attributes)
        }
        // A FLOW LOG, whose identity Amazon EC2 assigns the same way: `CreateFlowLogs` takes no
        // identifier for the flow log it turns on and answers the `fl-` id it minted, which is
        // what "Ref returns the Flow Log ID" hands back and what that type's one published
        // attribute ("Id") is. The value computed here is the stand-in a declaration is
        // resolved against until the create answers
        // ([`crate::state::provisioning::ec2_flow_log`]).
        crate::state::provisioning::ec2_flow_log::EC2_FLOW_LOG => {
            let id = ec2_network_identity(
                "fl",
                crate::state::provisioning::ec2_flow_log::ID_ATTRIBUTE,
                name,
                &mut attributes,
            );
            (id, attributes)
        }
        EC2_DHCP_OPTIONS => {
            let id = ec2_network_identity("dopt", "DhcpOptionsId", name, &mut attributes);
            (id, attributes)
        }
        EC2_VPN_GATEWAY => {
            let id = ec2_network_identity("vgw", "VPNGatewayId", name, &mut attributes);
            (id, attributes)
        }
        EC2_NETWORK_ACL => {
            let id = ec2_network_identity("acl", "Id", name, &mut attributes);
            (id, attributes)
        }
        EC2_NETWORK_INTERFACE => {
            let id = ec2_network_identity("eni", "Id", name, &mut attributes);
            (id, attributes)
        }
        EC2_VPC_ENDPOINT => {
            let id = ec2_network_identity("vpce", "Id", name, &mut attributes);
            (id, attributes)
        }
        // The network PLUMBING types whose identity Amazon EC2 assigns in exactly the same way:
        // "Ref returns the customer gateway ID" (`cgw-`), the subnet-network ACL association's
        // own id (`aclassoc-`, which `ReplaceNetworkAclAssociation` answers) and "Ref returns
        // the prefix list ID" (`pl-`). A prefix list's other published values — the ARN, the
        // owner and the version — are values only that service knows, so each carries the
        // service-assigned stand-in until the create answers and the deployment re-points it
        // ([`crate::state::provisioning::ec2_network_plumbing`]).
        crate::state::provisioning::ec2_network_plumbing::EC2_CUSTOMER_GATEWAY => {
            let id = ec2_network_identity("cgw", "CustomerGatewayId", name, &mut attributes);
            (id, attributes)
        }
        crate::state::provisioning::ec2_network_plumbing::EC2_SUBNET_NETWORK_ACL_ASSOCIATION => {
            let id = ec2_network_identity("aclassoc", "AssociationId", name, &mut attributes);
            (id, attributes)
        }
        crate::state::provisioning::ec2_network_plumbing::EC2_PREFIX_LIST => {
            let id = ec2_network_identity("pl", "PrefixListId", name, &mut attributes);
            for attribute in ["Arn", "OwnerId", "Version"] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (id, attributes)
        }
        // The Site-to-Site VPN CONNECTION, whose identity Amazon EC2 assigns the same way:
        // `CreateVpnConnection` takes no identifier for the connection it makes and answers the
        // `vpn-…` id it minted, which is what "Ref returns the VPN connection ID" hands back and
        // what the type's one published attribute is. The value computed here is the stand-in a
        // declaration is resolved against until the create answers
        // ([`crate::state::provisioning::ec2_vpn_connection`]).
        crate::state::provisioning::ec2_vpn_connection::EC2_VPN_CONNECTION => {
            let id = ec2_network_identity(
                "vpn",
                crate::state::provisioning::ec2_vpn_connection::VPN_CONNECTION_ID_ATTRIBUTE,
                name,
                &mut attributes,
            );
            (id, attributes)
        }
        // The ASSOCIATION that puts one route table on one subnet. Amazon EC2 mints the
        // `rtbassoc-…` id for it, which a declaration never states and no naming rule can
        // compute — so the physical id starts as the name CloudFormation computed and
        // "Fn::GetAtt Id", which IS that same identifier, carries it too; the deployment
        // re-points both at the id `AssociateRouteTable` answered
        // ([`crate::state::provisioning::ec2_vpc_network`]), exactly as an Elastic IP's
        // `PublicIp` is re-pointed.
        EC2_SUBNET_ROUTE_TABLE_ASSOCIATION => {
            attributes.insert("Id".to_string(), name.to_string());
            (name.to_string(), attributes)
        }
        // The four TRANSIT GATEWAY types, whose rows live beside each other
        // ([`transit_gateway`]) rather than inline here.
        EC2_TRANSIT_GATEWAY
        | EC2_TRANSIT_GATEWAY_ROUTE_TABLE
        | EC2_TRANSIT_GATEWAY_ATTACHMENT
        | EC2_TRANSIT_GATEWAY_VPC_ATTACHMENT => {
            transit_gateway::transit_gateway_return_values(resource_type, name, attributes)
        }
        // The three Amazon VPC IPAM types, whose rows live beside each other ([`ipam`])
        // rather than inline here.
        EC2_IPAM | EC2_IPAM_SCOPE | EC2_IPAM_POOL => {
            ipam::ipam_return_values(resource_type, name, attributes)
        }
        // The ENCLAVE CERTIFICATE IAM ROLE ASSOCIATION, whose row lives in a file of its own
        // ([`enclave_certificate_associations`]) rather than inline here.
        crate::state::provisioner::enclave_certificate_associations::EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION => {
            enclave_certificate_associations::enclave_certificate_association_return_values(
                name, attributes,
            )
        }
        // An Amazon EBS volume, whose identity Amazon EC2 assigns the same way: "Ref returns
        // the volume ID", and the type's one `Fn::GetAtt` attribute IS that id.
        EC2_VOLUME => {
            let id = ec2_network_identity("vol", "VolumeId", name, &mut attributes);
            (id, attributes)
        }
        // A CLIENT VPN ENDPOINT, whose identity Amazon EC2 assigns the same way again: "Ref
        // returns the Client VPN endpoint ID" — the `cvpn-endpoint-` + 17 hexadecimal form —
        // while the type publishes no `Fn::GetAtt` attribute at all, so no attribute is
        // recorded beside it. The computed id is only the stand-in a declaration is resolved
        // against before the endpoint exists ([`identity_is_service_assigned`] names the
        // type); the deployment re-points it at the id that service minted
        // ([`crate::state::provisioner::client_vpn`]).
        crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_ENDPOINT => (
            generated_service_id("cvpn-endpoint", name, EC2_ID_HEX_DIGITS),
            attributes,
        ),
        // A LAUNCH TEMPLATE, whose identity Amazon EC2 assigns the same way: "Ref returns the
        // launch template ID" (the `lt-` + 17 hexadecimal form), and whose published
        // `Fn::GetAtt` attributes are that same id and the two VERSION numbers of the
        // template — the latest and the default, both 1 for the one version
        // `CreateLaunchTemplate` creates ([`FIRST_LAUNCH_TEMPLATE_VERSION`]). The create
        // re-points all three at what EC2 answered.
        EC2_LAUNCH_TEMPLATE => {
            let id = ec2_network_identity("lt", "LaunchTemplateId", name, &mut attributes);
            for attribute in ["DefaultVersionNumber", "LatestVersionNumber"] {
                attributes.insert(
                    attribute.to_string(),
                    FIRST_LAUNCH_TEMPLATE_VERSION.to_string(),
                );
            }
            (id, attributes)
        }
        // An INSTANCE, whose identity Amazon EC2 assigns the same way again — "Ref returns the
        // ID of the instance", the `i-` + 17 hexadecimal form — and whose published
        // `Fn::GetAtt` attributes are NONE of them that id: they are the zone the instance was
        // placed in and its four addresses and DNS names, every one of which only Amazon EC2
        // can produce. Each therefore starts EMPTY, which is both what a reference to a
        // resource that does not exist yet can resolve to and what AWS answers for an address
        // an instance was never assigned; the launch's own answer and the read that follows the
        // instance coming up are what fill them (`crate::state::provisioning`'s instance
        // provider).
        EC2_INSTANCE => {
            for attribute in published_attribute_names(EC2_INSTANCE) {
                attributes.insert((*attribute).to_string(), String::new());
            }
            (
                generated_service_id("i", name, EC2_ID_HEX_DIGITS),
                attributes,
            )
        }
        // A SPOT FLEET REQUEST, whose identity Amazon EC2 assigns the same way once more — "Ref
        // returns the Spot Fleet request ID" — but in a form of its own: that service draws an
        // `sfr-` identifier with a UUID after it (`sfr-73fbd2ce-aa30-494c-8788-1cee4ffcbc91`)
        // rather than the hexadecimal run the network identifiers carry, so the stand-in is
        // built by the UUID derivation ([`generated_uuid`]). The type's one published attribute
        // IS that id, and the request re-points both at what EC2 answered.
        EC2_SPOT_FLEET => {
            let id = format!(
                "{SPOT_FLEET_REQUEST_ID_PREFIX}{}",
                generated_uuid(resource_type, name)
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // The three Amazon EFS types, whose identity that service MINTS and whose published
        // return values are built around it ([`crate::state::provisioning::efs_resources`]
        // creates each one and re-points these stand-ins at what Amazon EFS answered).
        //
        // "Ref returns the ID of the file system"; Fn::GetAtt: Arn, FileSystemId. The id is
        // the `fs-` + hexadecimal form every member of that service's API admits for a file
        // system (`^(arn:aws[-a-z]*:elasticfilesystem:[0-9a-z-:]+:file-system/fs-[0-9a-f]{8,40}\
        // |fs-[0-9a-f]{8,40})$`), never the name CloudFormation computed: the type declares no
        // name at all and `CreateFileSystem` takes none.
        EFS_FILE_SYSTEM => {
            let id = generated_service_id("fs", name, EFS_ID_HEX_DIGITS);
            attributes.insert(
                efs_resources::ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    EFS_ARN_NAMESPACE,
                    region,
                    &format!("file-system/{id}"),
                ),
            );
            attributes.insert(
                efs_resources::FILE_SYSTEM_ID_ATTRIBUTE.to_string(),
                id.clone(),
            );
            (id, attributes)
        }
        // "Ref returns the ID of the EFS access point"; Fn::GetAtt: AccessPointId, Arn — the
        // `fsap-` form that service's own `AccessPointId` admits.
        EFS_ACCESS_POINT => {
            let id = generated_service_id("fsap", name, EFS_ID_HEX_DIGITS);
            attributes.insert(
                efs_resources::ACCESS_POINT_ID_ATTRIBUTE.to_string(),
                id.clone(),
            );
            attributes.insert(
                efs_resources::ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    EFS_ARN_NAMESPACE,
                    region,
                    &format!("access-point/{id}"),
                ),
            );
            (id, attributes)
        }
        // "Ref returns the ID of the file system's mount target"; Fn::GetAtt: Id, IpAddress —
        // the `fsmt-` form that service's own `MountTargetId` admits, with `Id` carrying that
        // same identity. The ADDRESS is Amazon EFS's to choose unless the declaration states
        // one ("Otherwise, Amazon EFS assigns a free address in the subnet"), so a declaration
        // that states none carries the stand-in every value only the owning service can
        // produce is resolved against until its create has answered.
        EFS_MOUNT_TARGET => {
            let id = generated_service_id("fsmt", name, EFS_ID_HEX_DIGITS);
            attributes.insert(efs_resources::ID_ATTRIBUTE.to_string(), id.clone());
            let address = properties
                .get(efs_resources::IP_ADDRESS_ATTRIBUTE)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_else(|| {
                    service_assigned_document(name, efs_resources::IP_ADDRESS_ATTRIBUTE)
                });
            attributes.insert(efs_resources::IP_ADDRESS_ATTRIBUTE.to_string(), address);
            (id, attributes)
        }
        // The four S3 Files types, three of whose identities that service MINTS and whose
        // published return values are built around them
        // ([`crate::state::provisioning::s3files_resources`] creates each one and re-points
        // these stand-ins at what S3 Files answered).
        //
        // "Ref returns the ARN of the file system"; Fn::GetAtt: FileSystemArn, FileSystemId,
        // Status. The id is the `fs-` + hexadecimal form every member of that service's API
        // admits for a file system
        // (`^(arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}\
        // |fs-[0-9a-f]{17,40})$`), never the name CloudFormation computed: the type declares
        // no name at all and `CreateFileSystem` takes none. The STATUS is that service's to
        // report, so a declaration carries the stand-in every value only the owning service
        // can produce is resolved against until its create has answered.
        S3FILES_FILE_SYSTEM => {
            let id = generated_service_id(
                s3files_resources::FILE_SYSTEM_ID_PREFIX,
                name,
                s3files_resources::S3FILES_ID_HEX_DIGITS,
            );
            let arn = s3files_resources::file_system_arn(region, &id);
            attributes.insert(
                s3files_resources::FILE_SYSTEM_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            attributes.insert(s3files_resources::FILE_SYSTEM_ID_ATTRIBUTE.to_string(), id);
            attributes.insert(
                s3files_resources::STATUS_ATTRIBUTE.to_string(),
                service_assigned_document(name, s3files_resources::STATUS_ATTRIBUTE),
            );
            (arn, attributes)
        }
        // "Ref returns the ID of the access point"; Fn::GetAtt: AccessPointArn,
        // AccessPointId, Status — the `fsap-` form that service's own `AccessPointId` admits,
        // with the ARN built on it nesting inside the ARN of the file system the declaration
        // names it on, which is the one place that id lives.
        S3FILES_ACCESS_POINT => {
            let id = generated_service_id(
                s3files_resources::ACCESS_POINT_ID_PREFIX,
                name,
                s3files_resources::S3FILES_ID_HEX_DIGITS,
            );
            let file_system = properties
                .get(s3files_resources::FILE_SYSTEM_ID_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|declared| !declared.is_empty())
                .map(|declared| {
                    s3files_resources::bare_file_system_id(&declared).to_string()
                })
                .unwrap_or_else(|| {
                    generated_service_id(
                        s3files_resources::FILE_SYSTEM_ID_PREFIX,
                        name,
                        s3files_resources::S3FILES_ID_HEX_DIGITS,
                    )
                });
            attributes.insert(
                s3files_resources::ACCESS_POINT_ARN_ATTRIBUTE.to_string(),
                s3files_resources::access_point_arn(region, &file_system, &id),
            );
            attributes.insert(
                s3files_resources::ACCESS_POINT_ID_ATTRIBUTE.to_string(),
                id.clone(),
            );
            attributes.insert(
                s3files_resources::STATUS_ATTRIBUTE.to_string(),
                service_assigned_document(name, s3files_resources::STATUS_ATTRIBUTE),
            );
            (id, attributes)
        }
        // "Ref returns the ID of the mount target"; Fn::GetAtt: AvailabilityZoneId,
        // MountTargetId, NetworkInterfaceId, Status, VpcId — the `fsmt-` form that service's
        // own `MountTargetId` admits, with every value beside it one only that service can
        // report: the zone it placed the target in, the interface it attached, the state it is
        // in and the VPC the declared subnet belongs to.
        S3FILES_MOUNT_TARGET => {
            let id = generated_service_id(
                s3files_resources::MOUNT_TARGET_ID_PREFIX,
                name,
                s3files_resources::S3FILES_ID_HEX_DIGITS,
            );
            attributes.insert(
                s3files_resources::MOUNT_TARGET_ID_ATTRIBUTE.to_string(),
                id.clone(),
            );
            for attribute in [
                s3files_resources::AVAILABILITY_ZONE_ID_ATTRIBUTE,
                s3files_resources::NETWORK_INTERFACE_ID_ATTRIBUTE,
                s3files_resources::STATUS_ATTRIBUTE,
                s3files_resources::VPC_ID_ATTRIBUTE,
            ] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (id, attributes)
        }
        // "Ref returns the ID of the file system": a FILE SYSTEM POLICY is no resource of that
        // service's own but the IAM resource policy ON one, which `PutFileSystemPolicy`
        // addresses by the file system alone — so the file system the declaration names is the
        // resource's whole identity, and the type publishes no attribute of its own.
        S3FILES_FILE_SYSTEM_POLICY => {
            let file_system = properties
                .get(s3files_resources::FILE_SYSTEM_ID_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|declared| !declared.is_empty())
                .unwrap_or_else(|| name.to_string());
            (file_system, attributes)
        }
        // "Ref returns the Amazon Resource Name (ARN)"; Fn::GetAtt: Name. A service ARN
        // carries the CLUSTER that hosts it (`service/<cluster>/<name>`), which the
        // declaration names by short name or by cluster ARN and which defaults to the
        // `default` cluster — so the cluster is resolved once the resource the declaration
        // names has an identity ([`resolve_dependent_identities`]). The `Arn`/`ServiceArn`
        // the convention adds is that same ARN, since it is the service's physical id.
        ECS_SERVICE => {
            let cluster = properties
                .get("Cluster")
                .and_then(|value| text(value, scope, 0, budget))
                .map(|reference| ecs_cluster_name(&reference))
                .unwrap_or_else(|| ECS_DEFAULT_CLUSTER.to_string());
            attributes.insert("Name".to_string(), name.to_string());
            (
                ::emulator_server::emulator_arn(
                    "ecs",
                    region,
                    &format!("service/{cluster}/{name}"),
                ),
                attributes,
            )
        }
        // "Ref returns the ID of the task set" — which for this type is the TRIPLE Amazon ECS
        // addresses one by, the cluster and the service it lives in and the `id` that service
        // minted (`crate::state::provisioner::ecs_task_sets`); Fn::GetAtt: Id, that id itself.
        // The id is Amazon ECS's own to mint — `CreateTaskSet` takes none and answers the one
        // it assigned — so what the naming rules give the resource is the STAND-IN both are
        // resolved against until that create has answered, exactly as the AppConfig rollout
        // types' numbers are ([`identity_is_service_assigned`] names this type, and
        // `super::provisioning` re-points the identity and the attribute at what Amazon ECS
        // really answered).
        crate::state::provisioner::ecs_task_sets::ECS_TASK_SET => {
            attributes.insert(
                crate::state::provisioner::ecs_task_sets::ID_ATTRIBUTE.to_string(),
                service_assigned_document(
                    name,
                    crate::state::provisioner::ecs_task_sets::ID_ATTRIBUTE,
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the ARN of the listener"; Fn::GetAtt: ListenerArn. A listener's ARN
        // nests inside the ARN of the load balancer its declaration names
        // (`listener/<type>/<lb>/<lb id>/<listener id>`), so it is resolved once that load
        // balancer's identity is known ([`resolve_dependent_identities`]); a declaration
        // naming none leaves the listener with CloudFormation's own generated identity
        // rather than an ARN built on a value that is not one.
        ELB_LISTENER => {
            let listener_arn = properties
                .get("LoadBalancerArn")
                .and_then(|value| text(value, scope, 0, budget))
                .and_then(|parent| {
                    nested_elb_arn(
                        &parent,
                        ELB_LOAD_BALANCER_SEGMENT,
                        ELB_LISTENER_SEGMENT,
                        &service_assigned_label(ELB_LISTENER_ID_SALT, name, ELB_ID_HEX_DIGITS),
                    )
                });
            match listener_arn {
                Some(arn) => {
                    attributes.insert("ListenerArn".to_string(), arn.clone());
                    (arn, attributes)
                }
                None => (name.to_string(), attributes),
            }
        }
        // "Ref returns the rule ARN"; Fn::GetAtt: IsDefault, RuleArn. A rule's ARN nests
        // inside its listener's the same way. `IsDefault` is false for a rule a template
        // declares: a listener's default rule is created WITH the listener (it is that
        // listener's `DefaultActions`), never as a resource of its own.
        ELB_LISTENER_RULE => {
            let rule_arn = properties
                .get("ListenerArn")
                .and_then(|value| text(value, scope, 0, budget))
                .and_then(|parent| {
                    nested_elb_arn(
                        &parent,
                        ELB_LISTENER_SEGMENT,
                        ELB_LISTENER_RULE_SEGMENT,
                        &service_assigned_label(
                            ELB_LISTENER_RULE_ID_SALT,
                            name,
                            ELB_ID_HEX_DIGITS,
                        ),
                    )
                });
            attributes.insert("IsDefault".to_string(), false.to_string());
            match rule_arn {
                Some(arn) => {
                    attributes.insert("RuleArn".to_string(), arn.clone());
                    (arn, attributes)
                }
                None => (name.to_string(), attributes),
            }
        }
        // The Amazon Bedrock AgentCore types. Source for each one's identifiers: the
        // AgentCore control-plane model, whose `arnReference` traits name these very
        // resource types — `MemoryArn` references `AWS::BedrockAgentCore::Memory`,
        // `GatewayArn` `AWS::BedrockAgentCore::Gateway`, `AgentRuntimeArn`
        // `AWS::BedrockAgentCore::Runtime`, `WorkloadIdentityArnType`
        // `AWS::BedrockAgentCore::WorkloadIdentity`, and `CodeInterpreterArn` /
        // `BrowserArn` the two sandbox types — and whose create responses publish
        // the members a CloudFormation resource of that type returns. `Ref` returns the
        // resource's own identifier (the type's primary identifier) and `Fn::GetAtt` reads
        // the identifier and the ARN, each in the form the model's pattern fixes.
        //
        // Every identifier here is a STAND-IN: that control plane MINTS the id each of its
        // creates answers, so what a declaration is resolved against until the create has
        // answered is computed here, and `crate::state::provisioning` then re-points it — and
        // the attributes built around it — at what the create really answered
        // ([`crate::state::provisioner::Provisioner::BedrockAgentCoreRuntime`] and the arms
        // beside it). The members those responses carry that describe a resource's RUNNING
        // state (a status, a timestamp, a failure reason, a gateway's URL) are no property of
        // the type and are not carried.
        //
        // "Ref returns the memory id"; Fn::GetAtt: MemoryId, MemoryArn.
        "AWS::BedrockAgentCore::Memory" => {
            let id = generated_service_id(
                &agentcore_label(name, memory_label_char, false, 'm'),
                name,
                AGENTCORE_ID_SUFFIX_CHARS,
            );
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("memory/{id}"),
            );
            attributes.insert("MemoryId".to_string(), id.clone());
            attributes.insert("MemoryArn".to_string(), arn);
            (id, attributes)
        }
        // "Ref returns the agent runtime id"; Fn::GetAtt: AgentRuntimeId,
        // AgentRuntimeArn, AgentRuntimeVersion. A create answers version `1`
        // (`AgentRuntimeVersion` is `^([1-9][0-9]{0,4})$`, and the first version of a
        // runtime is its first), which is a value of the declared resource rather than of
        // its running state.
        "AWS::BedrockAgentCore::Runtime" => {
            let id = generated_service_id(
                &agentcore_label(name, runtime_label_char, false, 'r'),
                name,
                AGENTCORE_ID_SUFFIX_CHARS,
            );
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("runtime/{id}"),
            );
            attributes.insert("AgentRuntimeId".to_string(), id.clone());
            attributes.insert("AgentRuntimeArn".to_string(), arn);
            attributes.insert(
                "AgentRuntimeVersion".to_string(),
                FIRST_AGENTCORE_RUNTIME_VERSION.to_string(),
            );
            (id, attributes)
        }
        // The two SANDBOX types, the same shape one resource along. `CodeInterpreterId`
        // and `BrowserId` are `^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$` — the agent
        // runtime's label alphabet exactly, hence `runtime_label_char` — and their ARN
        // patterns admit `code-interpreter(-custom)?` / `browser(-custom)?`: the bare
        // segment is the service's built-in `aws.codeinterpreter.v1` /
        // `aws.browser.v1` sandbox, so a sandbox a template declares is a
        // customer-created one and carries the `-custom` segment.
        //
        // "Ref returns the code interpreter id"; Fn::GetAtt: CodeInterpreterId,
        // CodeInterpreterArn.
        "AWS::BedrockAgentCore::CodeInterpreter" => {
            let id = generated_service_id(
                &agentcore_label(name, runtime_label_char, false, 'c'),
                name,
                AGENTCORE_ID_SUFFIX_CHARS,
            );
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("code-interpreter-custom/{id}"),
            );
            attributes.insert("CodeInterpreterId".to_string(), id.clone());
            attributes.insert("CodeInterpreterArn".to_string(), arn);
            (id, attributes)
        }
        // "Ref returns the browser id"; Fn::GetAtt: BrowserId, BrowserArn.
        "AWS::BedrockAgentCore::Browser" => {
            let id = generated_service_id(
                &agentcore_label(name, runtime_label_char, false, 'b'),
                name,
                AGENTCORE_ID_SUFFIX_CHARS,
            );
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("browser-custom/{id}"),
            );
            attributes.insert("BrowserId".to_string(), id.clone());
            attributes.insert("BrowserArn".to_string(), arn);
            (id, attributes)
        }
        // "Ref returns the gateway id"; Fn::GetAtt: GatewayId, GatewayArn. A gateway
        // identifier is lower case only (`GatewayId`: `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`).
        "AWS::BedrockAgentCore::Gateway" => {
            let id = generated_service_id(
                &agentcore_label(name, gateway_label_char, true, 'g'),
                name,
                AGENTCORE_ID_SUFFIX_CHARS,
            );
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("gateway/{id}"),
            );
            attributes.insert("GatewayId".to_string(), id.clone());
            attributes.insert("GatewayArn".to_string(), arn);
            (id, attributes)
        }
        // One TARGET of such a gateway. "Ref returns" the type's primary identifier, which is
        // the PAIR every call on a target binds — the gateway and the `targetId` the control
        // plane minted ([`agentcore_gateway_target_identity`]) — and Fn::GetAtt reads that id
        // and the ARN of the gateway the target is served by. A `TargetId` is exactly ten
        // alphanumerics (`^[0-9a-zA-Z]{10}$`) and carries no label at all, so the id here is a
        // STAND-IN derived under its own salt, exactly as a data source's below is, and
        // `super::provisioning` re-points it and the identity built around it at what the
        // create really answered
        // ([`crate::state::provisioner::Provisioner::BedrockAgentCoreGatewayTarget`]). The
        // gateway half is the declaration's own, resolved through the template's intrinsics,
        // so a `Ref` to a gateway of the same stack carries the id that service minted for it
        // by the time the create is made.
        crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY_TARGET => {
            let target_id = service_assigned_label(
                AGENTCORE_TARGET_ID_SALT,
                name,
                AGENTCORE_TARGET_ID_DIGITS,
            );
            let gateway_id = properties
                .get(agentcore_targets::GATEWAY_TARGET_GATEWAY_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            attributes.insert(
                agentcore_targets::GATEWAY_TARGET_ID_ATTRIBUTE.to_string(),
                target_id.clone(),
            );
            attributes.insert(
                agentcore_targets::GATEWAY_TARGET_GATEWAY_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    AGENTCORE_ARN_SERVICE,
                    region,
                    &format!("gateway/{gateway_id}"),
                ),
            );
            (
                agentcore_gateway_target_identity(&gateway_id, &target_id),
                attributes,
            )
        }
        // A CUSTOMER-created browser is the same resource as the sandbox above under the name
        // the published registry gives it: the segment its ARN pattern admits for a browser a
        // template declares is the one the type's own name carries.
        crate::state::provisioner::BEDROCK_AGENTCORE_BROWSER_CUSTOM => {
            let id = generated_service_id(
                &agentcore_label(name, runtime_label_char, false, 'b'),
                name,
                AGENTCORE_ID_SUFFIX_CHARS,
            );
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("browser-custom/{id}"),
            );
            attributes.insert("BrowserId".to_string(), id.clone());
            attributes.insert("BrowserArn".to_string(), arn);
            (id, attributes)
        }
        // The rest of that estate, whose rows live beside each other
        // ([`agentcore_estate`]) rather than inline here.
        other if agentcore_estate_resource_of(other).is_some() => match agentcore_estate_resource_of(other) {
            Some(resource_kind) => agentcore_estate::estate_return_values(
                resource_kind,
                name,
                region,
                properties,
                scope,
                budget,
            ),
            None => (name.to_string(), attributes),
        },
        // Amazon Lex V2's model-building plane: the bot an `AWS::Lex::Bot` declares. "Ref
        // returns the bot Id"; Fn::GetAtt: Arn, Id. That service MINTS the id — `CreateBot`
        // answers a `botId` of `^[0-9a-zA-Z]{10}$`, which is what every bot-addressed call
        // takes and which the bot's NAME (`^([0-9a-zA-Z][_-]?){1,100}$`) is not — so the two
        // values here are STAND-INS of the forms that service's own model fixes, and
        // `super::provisioning` re-points them at what the create really answered
        // ([`crate::state::provisioner::lex_bots`]).
        lex_bots::LEX_BOT => {
            let id = service_assigned_label(
                lex_bots::LEX_BOT_ID_SALT,
                name,
                lex_bots::LEX_ID_DIGITS,
            );
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    lex_bots::LEX_ARN_NAMESPACE,
                    region,
                    &format!("{}/{id}", lex_bots::LEX_BOT_ARN_PATH),
                ),
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // The immutable VERSION of such a bot. "Fn::GetAtt … BotVersion: the version of the
        // bot", which is the numeric `NumericalBotVersion` (`^[0-9]+$`, length 1-5) Amazon Lex
        // assigns when it cuts the version — and exactly what the `botVersion` of an alias
        // takes, which is how the canonical template wires an aliased bot together. The number
        // is that service's to assign, so the value here is the one a FIRST version carries
        // ([`lex_bots::LEX_FIRST_BOT_VERSION`]) and `super::provisioning` re-points it at the
        // number `CreateBotVersion` really answered. The identity is that service's too — the
        // pair `(BotId, BotVersion)` the type's schema declares as its primary identifier, of
        // which the version half only exists once the create has answered — so the resource
        // keeps the identifier the naming rules computed until then.
        lex_bots::LEX_BOT_VERSION => {
            attributes.insert(
                lex_bots::LEX_BOT_VERSION_ATTRIBUTE.to_string(),
                lex_bots::LEX_FIRST_BOT_VERSION.to_string(),
            );
            (name.to_string(), attributes)
        }
        // The ALIAS that points at one of those versions. "Fn::GetAtt … Arn, BotAliasId,
        // BotAliasStatus". Amazon Lex mints the `botAliasId` the same way it mints a bot's id,
        // and the ARN carries the bot the alias belongs to beside it
        // (`bot-alias/<botId>/<botAliasId>`), so both are stand-ins re-pointed at what
        // `CreateBotAlias` answered; the status stands in as the one an alias is OPENED in,
        // which that create documents.
        lex_bots::LEX_BOT_ALIAS => {
            let alias_id = service_assigned_label(
                lex_bots::LEX_BOT_ALIAS_ID_SALT,
                name,
                lex_bots::LEX_ID_DIGITS,
            );
            let bot_id = properties
                .get("BotId")
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    lex_bots::LEX_ARN_NAMESPACE,
                    region,
                    &format!("{}/{bot_id}/{alias_id}", lex_bots::LEX_BOT_ALIAS_ARN_PATH),
                ),
            );
            attributes.insert("BotAliasId".to_string(), alias_id.clone());
            attributes.insert(
                "BotAliasStatus".to_string(),
                lex_bots::LEX_BOT_ALIAS_CREATING.to_string(),
            );
            (
                lex_bots::bot_alias_identity(&alias_id, &bot_id),
                attributes,
            )
        }
        // The resource-based POLICY attached to one of those bots or aliases. A policy is no
        // resource of that service's own — `CreateResourcePolicy` attaches it,
        // `DescribeResourcePolicy` answers it and `DeleteResourcePolicy` takes it away, each
        // addressed by the `resourceArn` alone — so the identity its schema declares is built
        // around the resource the document is ON: "Ref returns the Id", which is that ARN
        // followed by the type's own segment. The REVISION is that service's to assign, so the
        // value here is the one a newly attached policy carries
        // ([`lex_bots::LEX_FIRST_POLICY_REVISION`]) and `super::provisioning` re-points it, and
        // the identity built around the ARN, at what the call really answered.
        lex_bots::LEX_RESOURCE_POLICY => {
            let identity = properties
                .get(lex_bots::RESOURCE_ARN_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .filter(|stated| !stated.is_empty())
                .map_or_else(
                    // A declaration naming no resource at all states no policy this emulator
                    // could identify, so the resource keeps the identifier the naming rules
                    // computed until its create answers — which that service refuses, the
                    // member being required.
                    || name.to_string(),
                    |resource_arn| lex_bots::resource_policy_identity(&resource_arn),
                );
            attributes.insert(
                lex_bots::POLICY_ID_ATTRIBUTE.to_string(),
                identity.clone(),
            );
            attributes.insert(
                lex_bots::POLICY_REVISION_ID_ATTRIBUTE.to_string(),
                lex_bots::LEX_FIRST_POLICY_REVISION.to_string(),
            );
            (identity, attributes)
        }
        // Every other `AWS::Bedrock::*` row this table carries — the guardrail and its
        // immutable version, the flow, the knowledge base and its data source, the retrieval
        // instruction, the session, the
        // application inference profile, the three Amazon Bedrock Data Automation resources,
        // the account's enforced guardrail configuration, a resource policy, an automated
        // reasoning policy and a version of one, and an intelligent prompt router — lives
        // beside the others ([`bedrock_estate`]) rather than inline here.
        BEDROCK_GUARDRAIL
        | BEDROCK_GUARDRAIL_VERSION
        | BEDROCK_FLOW
        | BEDROCK_KNOWLEDGE_BASE
        | BEDROCK_DATA_SOURCE
        | BEDROCK_RETRIEVAL_INSTRUCTION
        | BEDROCK_SESSION
        | BEDROCK_APPLICATION_INFERENCE_PROFILE
        | BEDROCK_BLUEPRINT
        | BEDROCK_DATA_AUTOMATION_PROJECT
        | BEDROCK_DATA_AUTOMATION_LIBRARY
        | BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION
        | BEDROCK_RESOURCE_POLICY
        | BEDROCK_AUTOMATED_REASONING_POLICY
        | BEDROCK_AUTOMATED_REASONING_POLICY_VERSION
        | BEDROCK_INTELLIGENT_PROMPT_ROUTER => {
            bedrock_estate::row(declared, name, scope, budget, attributes)
        }
        // The Billing and Cost Management Dashboards control plane: the dashboard an
        // `AWS::BCM::Dashboard` declares and the scheduled report an
        // `AWS::BCM::ScheduledReport` declares. "Ref returns the Arn" for either, and
        // `Fn::GetAtt` reads the instants that service recorded beside it (and, for a
        // dashboard, the kind it records it as). That service MINTS the ARN — neither create
        // takes an identifier, and the resource segment carries a 32-hexadecimal-character
        // id of its own, with no Region segment at all — so the value here is a STAND-IN of
        // that form, which `super::provisioning` re-points at the ARN the create really
        // answered ([`super::provisioner::Provisioner::BcmDashboard`]). The instants and the
        // kind are that service's own, so each stands in until it has reported them.
        BCM_DASHBOARD | BCM_SCHEDULED_REPORT => {
            let (path, published) = if resource_type == BCM_DASHBOARD {
                (BCM_DASHBOARD_PATH, BCM_DASHBOARD_ATTRIBUTES)
            } else {
                (BCM_SCHEDULED_REPORT_PATH, BCM_SCHEDULED_REPORT_ATTRIBUTES)
            };
            let arn = ::emulator_server::emulator_arn(
                BCM_DASHBOARDS_ARN_NAMESPACE,
                "",
                &format!(
                    "{path}/{}",
                    crate::state::stable_identifier_digits(
                        &format!("{resource_type}/{name}"),
                        BCM_RESOURCE_ID_DIGITS
                    )
                ),
            );
            attributes.insert(BCM_ARN_ATTRIBUTE.to_string(), arn.clone());
            for attribute in published
                .iter()
                .filter(|attribute| **attribute != BCM_ARN_ATTRIBUTE)
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // Amazon VPC Lattice's own control plane: the service network an
        // `AWS::VpcLattice::ServiceNetwork` declares and the subscription an
        // `AWS::VpcLattice::AccessLogSubscription` declares. Either type's `Ref` returns the
        // resource's ARN (its primary identifier) and `Fn::GetAtt` reads that ARN, the id that
        // service minted and — for a network, the two instants of its clock; for a
        // subscription, the monitored resource it resolved. Both identifiers are that
        // service's own, so the values here are STAND-INS of their published forms
        // (`sn-`/`als-` plus 17 characters of `[0-9a-z]`), which `super::provisioning`
        // re-points at what each create really answered
        // ([`super::provisioner::Provisioner::VpcLatticeServiceNetwork`],
        // [`super::provisioner::Provisioner::VpcLatticeAccessLogSubscription`]).
        VPCLATTICE_SERVICE_NETWORK | VPCLATTICE_ACCESS_LOG_SUBSCRIPTION => {
            let (path, prefix, published) = if resource_type == VPCLATTICE_SERVICE_NETWORK {
                (
                    VPCLATTICE_SERVICE_NETWORK_PATH,
                    "sn",
                    VPCLATTICE_SERVICE_NETWORK_ATTRIBUTES,
                )
            } else {
                (
                    VPCLATTICE_ACCESS_LOG_SUBSCRIPTION_PATH,
                    "als",
                    VPCLATTICE_ACCESS_LOG_SUBSCRIPTION_ATTRIBUTES,
                )
            };
            let id = generated_service_id(prefix, name, VPCLATTICE_ID_CHARACTERS);
            let arn = ::emulator_server::emulator_arn(
                VPCLATTICE_ARN_NAMESPACE,
                region,
                &format!("{path}/{id}"),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert("Id".to_string(), id);
            for attribute in published
                .iter()
                .filter(|attribute| **attribute != "Arn" && **attribute != "Id")
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // Amazon CloudWatch investigations' own control plane: the investigation group an
        // `AWS::AIOps::InvestigationGroup` declares. "Ref returns the Arn" (the type's primary
        // identifier); Fn::GetAtt reads `Arn`, `CreatedBy`, `CreatedAt`, `LastModifiedBy` and
        // `LastModifiedAt`. That service MINTS the identifier inside the ARN —
        // `CreateInvestigationGroup` takes the group's name, role and configuration and no
        // identifier at all, and answers the `arn` it assigned, whose resource path carries
        // sixteen characters of its own (`InvestigationGroupArn`:
        // `…:investigation-group\/[A-Za-z0-9]{16}$`) — so the value here is a STAND-IN of that
        // same form, which `super::provisioning` re-points at the ARN the create really
        // answered ([`super::provisioner::Provisioner::AiOpsInvestigationGroup`]). The CALLER
        // that service records and the two instants of its clock are not computed here: each
        // reaches the resource off that service's own report of the group it created.
        AIOPS_INVESTIGATION_GROUP => {
            let arn = ::emulator_server::emulator_arn(
                AIOPS_ARN_NAMESPACE,
                region,
                &format!(
                    "{AIOPS_INVESTIGATION_GROUP_PATH}/{}",
                    derived_digits(
                        AIOPS_INVESTIGATION_GROUP_ID_SALT,
                        name,
                        AIOPS_INVESTIGATION_GROUP_ID_CHARACTERS,
                        Alphabet::Lower,
                    )
                ),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            (arn, attributes)
        }
        // The AWS Serverless Application Repository: the application an
        // `AWS::ServerlessRepo::Application` publishes. "Ref returns the application ARN" (the
        // type's primary identifier), built around the published name because that service
        // derives it from the name and mints nothing ([`sar::application_arn`]); the type
        // publishes no `Fn::GetAtt` attribute at all.
        sar::SERVERLESSREPO_APPLICATION => (sar::application_arn(region, name), attributes),
        // Amazon Braket's own control plane: the spending limit an `AWS::Braket::SpendingLimit`
        // declares, whose row lives beside this file ([`braket`]) rather than inline here.
        BRAKET_SPENDING_LIMIT => {
            braket::spending_limit_return_values(resource_type, name, region, attributes)
        }
        // AWS Support Authorization's own control plane: the support permit an
        // `AWS::SupportAuthZ::SupportPermit` declares, whose row lives beside this file
        // ([`support_authz`]) rather than inline here.
        SUPPORTAUTHZ_SUPPORT_PERMIT => {
            support_authz::support_permit_return_values(name, region, attributes)
        }
        // The Amazon Web Services Agent Registry control plane: the registry an
        // `AWS::AgentRegistry::Registry` declares and the record inside one an
        // `AWS::AgentRegistry::RegistryRecord` declares. Each type's `Ref` returns the ARN that
        // service minted (its primary identifier), and the stand-ins of both ARNs and of the
        // attributes beside them are computed off this match's own frame
        // ([`agent_registry_stand_in`] says what each type publishes).
        agent_registry_resources::AGENT_REGISTRY_REGISTRY
        | agent_registry_resources::AGENT_REGISTRY_REGISTRY_RECORD => {
            agent_registry_stand_in(resource_type, name, region, attributes)
        }
        // The Amazon Web Services DevOps Agent control plane: the agent space an
        // `AWS::DevOpsAgent::AgentSpace` declares, the association inside one an
        // `AWS::DevOpsAgent::Association` declares and the private connection an
        // `AWS::DevOpsAgent::PrivateConnection` declares. The first two have their identity
        // MINTED by that service and the third is named by its own declaration; the stand-ins of
        // all three and of the attributes beside them are computed off this match's own frame
        // ([`devops_agent_stand_in`] says what each type publishes).
        devops_agent_resources::DEVOPSAGENT_AGENT_SPACE
        | devops_agent_resources::DEVOPSAGENT_ASSOCIATION
        | devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION => {
            devops_agent_stand_in(resource_type, name, region, properties, attributes)
        }
        // Amazon Polly's own control plane: the pronunciation lexicon an
        // `AWS::Polly::Lexicon` declares. "Ref returns the lexicon ARN" (the type's primary
        // identifier), and `Fn::GetAtt` reads the type's one read-only value, `Id`, which is
        // that same ARN. Amazon Polly mints NEITHER: a lexicon is stored under the name the
        // declaration states and is addressed by that name alone, so the ARN is built around
        // it here exactly as that service reports it
        // (`LexiconAttributes$LexiconArn`) and `super::provisioning` re-points nothing
        // ([`super::provisioner::Provisioner::PollyLexicon`]).
        POLLY_LEXICON => {
            let arn = ::emulator_server::emulator_arn(
                POLLY_ARN_NAMESPACE,
                region,
                &format!("{POLLY_LEXICON_ARN_PATH}/{name}"),
            );
            attributes.insert(POLLY_LEXICON_ID_ATTRIBUTE.to_string(), arn.clone());
            (arn, attributes)
        }
        // AWS Chatbot's own control plane: the custom action an `AWS::Chatbot::CustomAction`
        // declares. "Ref returns the CustomActionArn", and `Fn::GetAtt` reads that same
        // `CustomActionArn`. AWS Chatbot mints NEITHER: the action's name is "included in the
        // Amazon Resource Name (ARN)" and every call on one addresses it by that ARN alone, so
        // it is built around the declared name here exactly as that service mints it
        // (`CustomActionArn`) and `super::provisioning` re-points nothing
        // ([`super::provisioner::Provisioner::ChatbotCustomAction`]). The ARN carries NO
        // region — a custom action is account-scoped
        // ([`CHATBOT_ACCOUNT_SCOPED_REGION`]) — so the same declaration names the same action
        // whichever Region the stack is deployed in.
        CHATBOT_CUSTOM_ACTION => {
            let arn = ::emulator_server::emulator_arn(
                CHATBOT_ARN_NAMESPACE,
                CHATBOT_ACCOUNT_SCOPED_REGION,
                &format!("{CHATBOT_CUSTOM_ACTION_PATH}/{name}"),
            );
            attributes.insert(
                CHATBOT_CUSTOM_ACTION_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // AWS HealthImaging's own control plane: the data store an
        // `AWS::HealthImaging::Datastore` declares ([`health_imaging::datastore_stand_in`]).
        health_imaging_datastores::HEALTH_IMAGING_DATASTORE => {
            health_imaging::datastore_stand_in(name, region, attributes)
        }
        // AWS HealthLake's own control plane: the FHIR data store an
        // `AWS::HealthLake::FHIRDatastore` declares. "Ref returns the DatastoreId";
        // Fn::GetAtt reads `DatastoreArn`, `DatastoreEndpoint`, `DatastoreId` and
        // `DatastoreStatus`. HealthLake MINTS that id — `CreateFHIRDatastore` takes no
        // identifier for the store and answers the `DatastoreId` it drew — so the id here is
        // a STAND-IN of that service's own form (32 lowercase hexadecimal characters, the
        // width the `AmazonResourceName` pattern's `datastore/fhir/.{32}` admits), with the
        // ARN built around it, and `super::provisioning` re-points both at what the create
        // really answered
        // ([`super::provisioner::Provisioner::HealthLakeFhirDatastore`]). The ENDPOINT that
        // service serves the store at and the STATUS it reports the store in are its own and
        // are not computed here: both reach the resource off its report of the store.
        HEALTHLAKE_FHIR_DATASTORE => {
            let datastore_id = derived_digits(
                HEALTHLAKE_DATASTORE_ID_SALT,
                name,
                HEALTHLAKE_ID_HEX_DIGITS,
                Alphabet::Lower,
            );
            attributes.insert(
                "DatastoreArn".to_string(),
                ::emulator_server::emulator_arn(
                    HEALTHLAKE_ARN_NAMESPACE,
                    region,
                    &format!("{HEALTHLAKE_DATASTORE_ARN_PATH}/{datastore_id}"),
                ),
            );
            attributes.insert(
                "DatastoreEndpoint".to_string(),
                service_assigned_document(name, "DatastoreEndpoint"),
            );
            attributes.insert("DatastoreId".to_string(), datastore_id.clone());
            attributes.insert(
                "DatastoreStatus".to_string(),
                service_assigned_document(name, "DatastoreStatus"),
            );
            (datastore_id, attributes)
        }
        // The same control plane's data transformation profile, which an
        // `AWS::HealthLake::DataTransformationProfile` declares. "Ref returns the profile
        // ARN" (the type's primary identifier); Fn::GetAtt reads the type's read-only values
        // ([`HEALTHLAKE_PROFILE_ATTRIBUTES`]). HealthLake mints that id too —
        // `CreateDataTransformationProfile` takes no identifier and answers the `ProfileId`
        // it drew (`^[a-f0-9]{32}$`) — so the id and the ARN here are STAND-INS of that form,
        // which `super::provisioning` re-points at the id the create really answered and the
        // ARN composed around it
        // ([`super::provisioner::Provisioner::HealthLakeDataTransformationProfile`]). The
        // VERSION and the TARGET FORMAT a created profile carries are what that create's own
        // contract states, so both are computed; the instant it recorded is that service's
        // clock and reaches the resource off its own answer.
        HEALTHLAKE_DATA_TRANSFORMATION_PROFILE => {
            let profile_id = derived_digits(
                HEALTHLAKE_PROFILE_ID_SALT,
                name,
                HEALTHLAKE_ID_HEX_DIGITS,
                Alphabet::Lower,
            );
            let arn = ::emulator_server::emulator_arn(
                HEALTHLAKE_ARN_NAMESPACE,
                region,
                &format!("{HEALTHLAKE_PROFILE_ARN_PATH}/{profile_id}"),
            );
            attributes.insert(
                "LastUpdatedAt".to_string(),
                service_assigned_document(name, "LastUpdatedAt"),
            );
            attributes.insert("ProfileArn".to_string(), arn.clone());
            attributes.insert("ProfileId".to_string(), profile_id);
            attributes.insert(
                "TargetFormat".to_string(),
                HEALTHLAKE_PROFILE_TARGET_FORMAT.to_string(),
            );
            attributes.insert(
                "Version".to_string(),
                HEALTHLAKE_PROFILE_DRAFT_VERSION.to_string(),
            );
            (arn, attributes)
        }
        // Amazon SES Mail Manager's own control plane: the five resources the
        // `AWS::SES::MailManager*` types declare. Each type's `Ref` returns the identifier
        // Mail Manager minted (its primary identifier) and `Fn::GetAtt` reads that identifier
        // and the ARN built around it. The identifiers are that service's own — none of its
        // creates takes a member for one, and each answers the id it drew — so the values here
        // are STAND-INS of those forms, which `super::provisioning` re-points at what the
        // create really answered
        // ([`super::provisioner::Provisioner::MailManagerResource`]). An ARCHIVE's
        // `ArchiveState` is that service's own and is not computed here: it reaches the
        // resource off its report of the archive.
        SES_MAILMANAGER_ADDRESS_LIST
        | SES_MAILMANAGER_ARCHIVE
        | SES_MAILMANAGER_RELAY
        | SES_MAILMANAGER_RULE_SET
        | SES_MAILMANAGER_TRAFFIC_POLICY => {
            let (salt, path, id_prefix, id_attribute, arn_attribute) = match resource_type {
                SES_MAILMANAGER_ADDRESS_LIST => (
                    SES_MAILMANAGER_ADDRESS_LIST_ID_SALT,
                    SES_MAILMANAGER_ADDRESS_LIST_PATH,
                    "",
                    "AddressListId",
                    "AddressListArn",
                ),
                SES_MAILMANAGER_ARCHIVE => (
                    SES_MAILMANAGER_ARCHIVE_ID_SALT,
                    SES_MAILMANAGER_ARCHIVE_PATH,
                    SES_MAILMANAGER_ARCHIVE_ID_PREFIX,
                    "ArchiveId",
                    "ArchiveArn",
                ),
                SES_MAILMANAGER_RELAY => (
                    SES_MAILMANAGER_RELAY_ID_SALT,
                    SES_MAILMANAGER_RELAY_PATH,
                    "",
                    "RelayId",
                    "RelayArn",
                ),
                SES_MAILMANAGER_RULE_SET => (
                    SES_MAILMANAGER_RULE_SET_ID_SALT,
                    SES_MAILMANAGER_RULE_SET_PATH,
                    "",
                    "RuleSetId",
                    "RuleSetArn",
                ),
                // The one remaining arm of the five this branch is reached for.
                _ => (
                    SES_MAILMANAGER_TRAFFIC_POLICY_ID_SALT,
                    SES_MAILMANAGER_TRAFFIC_POLICY_PATH,
                    "",
                    "TrafficPolicyId",
                    "TrafficPolicyArn",
                ),
            };
            let resource_id = format!(
                "{id_prefix}{}",
                derived_digits(salt, name, SES_MAILMANAGER_ID_HEX_DIGITS, Alphabet::Lower)
            );
            attributes.insert(
                arn_attribute.to_string(),
                ::emulator_server::emulator_arn(
                    SES_ARN_NAMESPACE,
                    region,
                    &format!("{path}/{resource_id}"),
                ),
            );
            attributes.insert(id_attribute.to_string(), resource_id.clone());
            if resource_type == SES_MAILMANAGER_ARCHIVE {
                attributes.insert(
                    "ArchiveState".to_string(),
                    service_assigned_document(name, "ArchiveState"),
                );
            }
            (resource_id, attributes)
        }
        // The Amazon IVS real-time (stages) control plane: the five resources the
        // `AWS::IVS::*` real-time types declare, whose rows live beside each other
        // ([`ivs_realtime`]) rather than inline here.
        IVS_ENCODER_CONFIGURATION
        | IVS_PUBLIC_KEY
        | IVS_STAGE
        | IVS_INGEST_CONFIGURATION
        | IVS_STORAGE_CONFIGURATION => {
            ivs_realtime::ivs_realtime_return_values(resource_type, region, name, attributes)
        }
        // The Amazon IVS LOW-LATENCY streaming control plane: the channel, its stream key,
        // the playback key pair, the recording configuration and the playback restriction
        // policy the five low-latency `AWS::IVS::*` types declare, whose rows live beside
        // each other ([`ivs_resources`]) rather than inline here.
        IVS_CHANNEL
        | IVS_STREAM_KEY
        | IVS_PLAYBACK_KEY_PAIR
        | IVS_RECORDING_CONFIGURATION
        | IVS_PLAYBACK_RESTRICTION_POLICY => {
            ivs_resources::ivs_return_values(resource_type, region, name, attributes)
        }
        // The Amazon IVS CHAT control plane: the chat room and the logging configuration the
        // two `AWS::IVSChat::*` types declare, whose rows live beside each other
        // ([`ivschat_resources`]) rather than inline here.
        IVSCHAT_ROOM | IVSCHAT_LOGGING_CONFIGURATION => {
            ivschat_resources::ivschat_return_values(resource_type, region, name, attributes)
        }
        // Amazon EMR Serverless: the application an `AWS::EMRServerless::Application` declares,
        // whose row lives beside this file ([`super::emr_serverless`]) rather than inline here.
        emr_serverless_applications::EMRSERVERLESS_APPLICATION => {
            super::emr_serverless::application_return_values(region, name, attributes)
        }
        // Amazon EMR on EKS: the virtual cluster an `AWS::EMRContainers::VirtualCluster` declares,
        // whose row lives beside the application's ([`super::emr_serverless`]).
        crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER => {
            super::emr_serverless::virtual_cluster_return_values(region, name, attributes)
        }
        // ...and the job template and the security configuration of that same control plane,
        // whose rows live beside it.
        crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE
        | crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION => {
            super::emr_serverless::emr_containers_estate_return_values(
                resource_type,
                region,
                name,
                attributes,
            )
        }
        // Amazon Managed Service for Prometheus: the workspace, the anomaly detector inside one
        // and the rule groups namespace inside one, whose rows live beside each other
        // ([`aps_resources`]) rather than inline here. (An `AWS::APS::ResourcePolicy` has no row
        // at all: its identity is the `WorkspaceArn` its declaration states, which is what the
        // default below already gives it, and it publishes no attribute.)
        APS_WORKSPACE | APS_ANOMALY_DETECTOR | APS_RULE_GROUPS_NAMESPACE => {
            aps_resources::aps_return_values(
                resource_type,
                properties,
                region,
                name,
                scope,
                budget,
                attributes,
            )
        }
        // AWS Resilience Hub's V2 control plane: the policy, the service, one function of such
        // a service, the system and one user journey of such a system, whose rows live beside
        // each other ([`resiliencehubv2`]) rather than inline here.
        crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY
        | crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SERVICE
        | crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION
        | crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_SYSTEM
        | crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY => {
            resiliencehubv2::resiliencehubv2_return_values(
                resource_type,
                properties,
                region,
                name,
                scope,
                budget,
                attributes,
            )
        }
        // AWS Global Accelerator's own control plane: the accelerator, one of its listeners,
        // one of that listener's endpoint groups and a cross-account attachment, whose rows
        // live beside each other ([`global_accelerator_rows`]) rather than inline here.
        other if crate::state::provisioner::global_accelerator::resource_of(other).is_some() => {
            global_accelerator_rows::global_accelerator_return_values(
                resource_type,
                properties,
                name,
                scope,
                budget,
                attributes,
            )
        }
        // AWS Security Hub's V2 control plane: the subscription, the account's cross-Region
        // aggregator and one automation rule of that subscription, whose rows live beside each
        // other ([`securityhub_v2_rows`]) rather than inline here.
        crate::state::provisioner::securityhub_v2::SECURITYHUB_HUB_V2
        | crate::state::provisioner::securityhub_v2::SECURITYHUB_AGGREGATOR_V2
        | crate::state::provisioner::securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2 => {
            securityhub_v2_rows::securityhub_v2_return_values(
                resource_type,
                region,
                name,
                attributes,
            )
        }
        // AWS Elemental MediaPackage v2: the channel group, the channel and the origin endpoint
        // the three NAMED `AWS::MediaPackageV2::*` types declare, whose rows live beside each
        // other ([`mediapackagev2_rows`]) rather than inline here.
        MEDIAPACKAGEV2_CHANNEL_GROUP
        | MEDIAPACKAGEV2_CHANNEL
        | MEDIAPACKAGEV2_ORIGIN_ENDPOINT => mediapackagev2_rows::mediapackagev2_return_values(
            resource_type,
            properties,
            region,
            name,
            scope,
            budget,
            attributes,
        ),
        // AWS Direct Connect's own control plane: the gateway an
        // `AWS::DirectConnect::DirectConnectGateway` declares and the group an
        // `AWS::DirectConnect::ResiliencyGroup` declares. Either type's `Ref` returns the
        // resource's ARN (its primary identifier) and `Fn::GetAtt` reads the identifier that
        // service minted. Both identifiers are that service's own — `CreateDirectConnectGateway`
        // answers a `directConnectGatewayId` it drew, and `CreateResiliencyGroup` a
        // `resiliencyGroupId` of the form its own pattern states — so the values here are
        // STAND-INS of those forms, which `super::provisioning` re-points at what each create
        // really answered
        // ([`super::provisioner::Provisioner::DirectConnectGateway`],
        // [`super::provisioner::Provisioner::DirectConnectResiliencyGroup`]). An ARN of this
        // service carries NO Region, which is what `ResiliencyGroupArn`'s pattern states, so the
        // Region is not written into either.
        DIRECT_CONNECT_GATEWAY => {
            let gateway_id = generated_uuid(resource_type, name);
            let arn = ::emulator_server::emulator_arn(
                DIRECT_CONNECT_ARN_NAMESPACE,
                "",
                &format!("{DIRECT_CONNECT_GATEWAY_PATH}/{gateway_id}"),
            );
            attributes.insert("DirectConnectGatewayId".to_string(), gateway_id);
            (arn, attributes)
        }
        DIRECT_CONNECT_RESILIENCY_GROUP => {
            let group_id = format!(
                "{DIRECT_CONNECT_RESILIENCY_GROUP_ID_PREFIX}-{}",
                service_assigned_label(
                    DIRECT_CONNECT_RESILIENCY_GROUP_ID_SALT,
                    name,
                    DIRECT_CONNECT_RESILIENCY_GROUP_ID_DIGITS,
                )
            );
            let arn = ::emulator_server::emulator_arn(
                DIRECT_CONNECT_ARN_NAMESPACE,
                "",
                &format!("{DIRECT_CONNECT_RESILIENCY_GROUP_PATH}/{group_id}"),
            );
            attributes.insert("ResiliencyGroupId".to_string(), group_id);
            (arn, attributes)
        }
        // Amazon VPC Lattice's own control plane: the resource gateway, the resource
        // configuration and the two associations a template declares beside the service
        // network above. Each type's `Ref` returns the resource's ARN (its primary
        // identifier) and `Fn::GetAtt` reads that ARN and the `Id` inside it. That service
        // MINTS both — every one of those creates answers an id it drew (`rgw-`, `rcfg-`,
        // `snra-`, `snva-`, each 17 characters) with the ARN built around it — so the values
        // here are STAND-INS of those forms, which `super::provisioning` re-points at what
        // each create really answered
        // ([`super::provisioner::vpc_lattice_resources`]).
        //
        // The VPC association publishes two values BESIDE that identity — the instant that
        // service recorded it at and the status it reports it in — and neither is a value
        // these rules could compute: each carries the stand-in every service-assigned value
        // carries here ([`service_assigned_document`]) until that service's own report of the
        // association replaces it, where the resource comes up.
        VPCLATTICE_RESOURCE_GATEWAY
        | VPCLATTICE_RESOURCE_CONFIGURATION
        | VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION
        | VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION => {
            let (path, prefix, published) = match resource_type {
                VPCLATTICE_RESOURCE_GATEWAY => (
                    VPCLATTICE_RESOURCE_GATEWAY_PATH,
                    VPCLATTICE_RESOURCE_GATEWAY_ID_PREFIX,
                    VPCLATTICE_RESOURCE_ACCESS_ATTRIBUTES,
                ),
                VPCLATTICE_RESOURCE_CONFIGURATION => (
                    VPCLATTICE_RESOURCE_CONFIGURATION_PATH,
                    VPCLATTICE_RESOURCE_CONFIGURATION_ID_PREFIX,
                    VPCLATTICE_RESOURCE_ACCESS_ATTRIBUTES,
                ),
                VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION => (
                    VPCLATTICE_RESOURCE_ASSOCIATION_PATH,
                    VPCLATTICE_RESOURCE_ASSOCIATION_ID_PREFIX,
                    VPCLATTICE_RESOURCE_ACCESS_ATTRIBUTES,
                ),
                _ => (
                    VPCLATTICE_VPC_ASSOCIATION_PATH,
                    VPCLATTICE_VPC_ASSOCIATION_ID_PREFIX,
                    VPCLATTICE_VPC_ASSOCIATION_ATTRIBUTES,
                ),
            };
            let id = generated_service_id(prefix, name, VPCLATTICE_ID_CHARACTERS);
            let arn = ::emulator_server::emulator_arn(
                VPCLATTICE_ARN_NAMESPACE,
                region,
                &format!("{path}/{id}"),
            );
            attributes.insert(VPCLATTICE_ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(VPCLATTICE_ID_ATTRIBUTE.to_string(), id);
            for attribute in published.iter().filter(|attribute| {
                **attribute != VPCLATTICE_ARN_ATTRIBUTE && **attribute != VPCLATTICE_ID_ATTRIBUTE
            }) {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // CloudWatch Application Signals' own control plane: the service level objective an
        // `AWS::ApplicationSignals::ServiceLevelObjective` declares. "Ref returns the ARN",
        // which that service builds from its own namespace, the Region and the objective's
        // NAME — the same ARN this computes, since both are built from the one account id this
        // emulator mints (`slo_arn` in that service's own state module) — so the identity is
        // computable here and `identity_is_service_assigned` does not name the type. The four
        // read-only values beside it are Application Signals' own (the two instants of its
        // clock, which of the two indicators the objective was created with, and the metric
        // source that indicator names), so each stands in until `super::provisioning` has
        // reported what that service really answered
        // ([`super::provisioner::Provisioner::ApplicationSignalsServiceLevelObjective`]).
        APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE => {
            let arn = ::emulator_server::emulator_arn(
                APPLICATION_SIGNALS_ARN_NAMESPACE,
                region,
                &format!("{APPLICATION_SIGNALS_SLO_PATH}/{name}"),
            );
            attributes.insert(
                APPLICATION_SIGNALS_SLO_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            for attribute in APPLICATION_SIGNALS_SLO_ATTRIBUTES
                .iter()
                .filter(|attribute| **attribute != APPLICATION_SIGNALS_SLO_ARN_ATTRIBUTE)
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // The two configurations the PRIVATE Amazon ECR registry itself holds — its signing
        // configuration and its scanning configuration — and the two documents beside them — its
        // resource-based policy and its replication configuration — each identified by that
        // REGISTRY rather than by a name of its own, whose rows live beside each other
        // ([`ecr_registry`]).
        ECR_SIGNING_CONFIGURATION | ECR_REGISTRY_SCANNING_CONFIGURATION
        | ECR_REGISTRY_POLICY | ECR_REPLICATION_CONFIGURATION => {
            ecr_registry::registry_configuration_return_values(attributes)
        }
        // ...and the repository creation template, whose `Ref` is the prefix it applies to.
        crate::state::provisioner::ECR_REPOSITORY_CREATION_TEMPLATE => {
            ecr_registry::creation_template_return_values(name, attributes)
        }
        // The account's own autoshift observer notification status, whose row lives beside the
        // others of its service ([`arc_zonal_shift`]) rather than inline here.
        crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS => {
            arc_zonal_shift::observer_notification_status_return_values(region, attributes)
        }
        // The grouping configuration an `AWS::ApplicationSignals::GroupingConfiguration`
        // declares. `PutGroupingConfiguration` keeps ONE configuration per account and Region
        // ("Creates or updates the grouping configuration for this account"), takes no
        // identifier for it and answers a record that carries no account member at all — the
        // configuration is the singleton of the account the call was signed for. So the
        // resource's identity is that ACCOUNT rather than a name of its own, which is what both
        // the physical id and the `AccountId` this type publishes carry, and a second
        // declaration of the type in the same account names the same resource. Its `UpdatedAt`
        // is that service's clock and stands in until `super::provisioning` has reported what
        // the put answered
        // ([`super::provisioner::Provisioner::ApplicationSignalsGroupingConfiguration`]).
        APPLICATION_SIGNALS_GROUPING_CONFIGURATION => {
            let account_id = ::emulator_server::emulator_account_id().to_string();
            attributes.insert(
                APPLICATION_SIGNALS_ACCOUNT_ID_ATTRIBUTE.to_string(),
                account_id.clone(),
            );
            for attribute in APPLICATION_SIGNALS_GROUPING_CONFIGURATION_ATTRIBUTES
                .iter()
                .filter(|attribute| **attribute != APPLICATION_SIGNALS_ACCOUNT_ID_ATTRIBUTE)
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (account_id, attributes)
        }
        // The instrumentation point an `AWS::ApplicationSignals::InstrumentationConfig`
        // declares. Its primary identifier is the COMPOSITE of the four dimensions every read
        // and delete of one addresses it by and the `LocationHash` that service computed from
        // the LOCATION ([`APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_IDENTITY`]), so that is
        // what a `Ref` to one resolves to ([`instrumentation_config_identity`]); the ARN
        // `CreateInstrumentationConfiguration` minted around that same hash is published BESIDE
        // it, as this type's `Arn`.
        //
        // The hash is no value a naming rule computes, which is what
        // [`identity_is_service_assigned`] names this type for: the identity and the ARN here
        // are STAND-INS carrying a stable digest of the declared location at the width that
        // member has, re-pointed at what the create really answered
        // ([`super::provisioner::Provisioner::ApplicationSignalsInstrumentationConfig`]). The
        // instant is that service's clock, so it stands in beside them.
        APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG => {
            let mut declared_part = |property: &str| {
                properties
                    .get(property)
                    .and_then(|value| text(value, scope, 0, budget))
                    .unwrap_or_default()
            };
            let instrumentation_type =
                declared_part(APPLICATION_SIGNALS_INSTRUMENTATION_TYPE_PROPERTY);
            let service = declared_part(APPLICATION_SIGNALS_SERVICE_PROPERTY);
            let environment = declared_part(APPLICATION_SIGNALS_ENVIRONMENT_PROPERTY);
            let signal_type = declared_part(APPLICATION_SIGNALS_SIGNAL_TYPE_PROPERTY);
            // The location is a STRUCTURE rather than a scalar, so what the stand-in hashes is
            // the declaration's own spelling of it, under the NAME CloudFormation computed for
            // this resource: stable for one declaration, and different for two — so two
            // declarations that state the same location, or that state none at all, never stand
            // in under one identity while the create that settles it is still to come.
            let location = properties
                .get(APPLICATION_SIGNALS_LOCATION_PROPERTY)
                .map(ToString::to_string)
                .unwrap_or_default();
            let location_hash = crate::state::stable_identifier_digits(
                &format!("{name}/{location}"),
                APPLICATION_SIGNALS_LOCATION_HASH_CHARS,
            );
            attributes.insert(
                APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    APPLICATION_SIGNALS_ARN_NAMESPACE,
                    region,
                    &format!(
                        "{APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_PATH}/{service}/\
                         {environment}/{signal_type}/{location_hash}"
                    ),
                ),
            );
            // The hash is the one part of the identity this computes a value for, so it is
            // published as the attribute that carries it rather than standing in as a document:
            // the identity, the ARN and `Fn::GetAtt LocationHash` then name one location.
            attributes.insert(
                APPLICATION_SIGNALS_LOCATION_HASH_ATTRIBUTE.to_string(),
                location_hash.clone(),
            );
            // Every other published value is that service's own clock, so it stands in until
            // the create has reported it.
            for attribute in APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_ATTRIBUTES.iter().filter(
                |attribute| {
                    **attribute != APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_ARN_ATTRIBUTE
                        && **attribute != APPLICATION_SIGNALS_LOCATION_HASH_ATTRIBUTE
                },
            ) {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (
                instrumentation_config_identity(
                    &instrumentation_type,
                    &service,
                    &environment,
                    &signal_type,
                    &location_hash,
                ),
                attributes,
            )
        }
        // Every Clean Rooms and Clean Rooms ML ESTATE row — the collaboration, the membership,
        // the training dataset, the configured model algorithm and its association — lives
        // beside the others ([`super::cleanrooms_estate_rows`]) rather than inline here, as the
        // four COLLABORATION-CONTENT rows below do.
        CLEANROOMSML_TRAINING_DATASET
        | cleanrooms_estate::CLEANROOMS_COLLABORATION
        | cleanrooms_estate::CLEANROOMS_MEMBERSHIP
        | cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM
        | cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION => {
            super::cleanrooms_estate_rows::cleanrooms_estate_return_values(
                resource_type,
                region,
                name,
                attributes,
            )
        }
        // The four Clean Rooms COLLABORATION-CONTENT rows live beside one another
        // ([`super::cleanrooms_tables`]) rather than inline here.
        content::CLEANROOMS_CONFIGURED_TABLE
        | content::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION
        | content::CLEANROOMS_ANALYSIS_TEMPLATE
        | content::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE => {
            super::cleanrooms_tables::cleanrooms_content_return_values(
                declared, name, scope, budget, attributes,
            )
        }
        // Quick Setup's own control plane: the configuration manager an
        // `AWS::SSMQuickSetup::ConfigurationManager` declares. "Ref returns the ManagerArn"
        // (the type's primary identifier); Fn::GetAtt reads `ManagerArn` beside the two
        // instants and the status summaries that service keeps. Quick Setup MINTS the ARN —
        // `CreateConfigurationManager` takes no identifier for the manager and answers the
        // `ManagerArn` it assigned, whose resource path carries a uuid of its own — so the
        // value here is a STAND-IN of that form, which `super::provisioning` re-points at the
        // ARN the create really answered
        // ([`super::provisioner::Provisioner::SsmQuickSetupConfigurationManager`]).
        SSM_QUICKSETUP_CONFIGURATION_MANAGER => {
            let arn = ::emulator_server::emulator_arn(
                SSM_QUICKSETUP_ARN_NAMESPACE,
                region,
                &format!(
                    "{SSM_QUICKSETUP_CONFIGURATION_MANAGER_PATH}/{}",
                    generated_uuid(resource_type, name)
                ),
            );
            attributes.insert(
                SSM_QUICKSETUP_CONFIGURATION_MANAGER_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // CloudHSM's own control plane: the cluster an `AWS::CloudHSM::Cluster` declares. "Ref
        // returns the cluster ARN" (the type's primary identifier); Fn::GetAtt reads
        // [`CLOUDHSM_CLUSTER_ATTRIBUTES`]. That service MINTS the identity — `CreateCluster`
        // takes no identifier for the cluster and answers the `ClusterId` it assigned
        // (`^cluster-[2-7a-zA-Z]{11,16}$`), which is what the ARN carries — so the id here is a
        // STAND-IN over that pattern's own alphabet and the ARN is built around it, and
        // `super::provisioning` re-points both at what the create really answered
        // ([`super::provisioner::Provisioner::CloudHsmCluster`]). The cluster's STATE, the VPC
        // its subnets are in, the security group that service made for it and the backup policy
        // it keeps its backups under are values only CloudHSM can report, so each stands in
        // until it has reported them.
        CLOUDHSM_CLUSTER => {
            let cluster_id = format!(
                "{CLOUDHSM_CLUSTER_ID_PREFIX}{}",
                derived_over(
                    CLOUDHSM_CLUSTER_ID_SALT,
                    name,
                    CLOUDHSM_CLUSTER_ID_CHARS,
                    CLOUDHSM_CLUSTER_ID_ALPHABET,
                )
            );
            let arn = ::emulator_server::emulator_arn(
                CLOUDHSM_ARN_NAMESPACE,
                region,
                &format!("{CLOUDHSM_CLUSTER_PATH}/{cluster_id}"),
            );
            attributes.insert(CLOUDHSM_CLUSTER_ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(CLOUDHSM_CLUSTER_ID_ATTRIBUTE.to_string(), cluster_id);
            for attribute in [
                CLOUDHSM_CLUSTER_BACKUP_POLICY_ATTRIBUTE,
                CLOUDHSM_CLUSTER_SECURITY_GROUP_ATTRIBUTE,
                CLOUDHSM_CLUSTER_STATE_ATTRIBUTE,
                CLOUDHSM_CLUSTER_VPC_ID_ATTRIBUTE,
            ] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (arn, attributes)
        }
        // AWS End User Messaging SMS and Voice's own control plane: the seven
        // `AWS::SMSVOICE::*` resources a template declares
        // ([`super::provisioner::sms_voice`]).
        //
        // A CONFIGURATION SET and an OPT-OUT LIST are NAMED by the declaration: "Ref returns
        // the configuration set name" / "the opt-out list name", which is the identifier
        // every call of that service addresses one by, so the physical id is that name and
        // the one attribute each publishes is the `Arn` built around it — the same ARN the
        // owning service mints, since both are built from the one account id this emulator
        // mints and the resource's own name.
        SMSVOICE_CONFIGURATION_SET | SMSVOICE_OPT_OUT_LIST => {
            let path = if resource_type == SMSVOICE_CONFIGURATION_SET {
                SMSVOICE_CONFIGURATION_SET_PATH
            } else {
                SMSVOICE_OPT_OUT_LIST_PATH
            };
            attributes.insert(
                SMSVOICE_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    SMSVOICE_ARN_NAMESPACE,
                    region,
                    &format!("{path}/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // The four whose identity that service ASSIGNS: a PROTECT CONFIGURATION, an RCS
        // AGENT, a REGISTRATION and a REGISTRATION ATTACHMENT. None of their creates takes an
        // identifier for the resource, and each answers the identifier it drew — which is
        // what that type's `Ref` returns and the handle every later call on the resource
        // takes — so the id here is a STAND-IN of that service's own form (its resource kind
        // followed by [`SMSVOICE_ID_HEX_DIGITS`] hexadecimal digits), with the ARN built
        // around it, and `super::provisioning` re-points both at what the create really
        // answered ([`super::provisioner::Provisioner::SmsVoiceResource`]).
        SMSVOICE_PROTECT_CONFIGURATION
        | SMSVOICE_RCS_AGENT
        | SMSVOICE_REGISTRATION
        | SMSVOICE_REGISTRATION_ATTACHMENT => {
            let (prefix, path, id_attribute) = match resource_type {
                SMSVOICE_PROTECT_CONFIGURATION => (
                    SMSVOICE_PROTECT_CONFIGURATION_ID_PREFIX,
                    SMSVOICE_PROTECT_CONFIGURATION_PATH,
                    SMSVOICE_PROTECT_CONFIGURATION_ID_ATTRIBUTE,
                ),
                SMSVOICE_RCS_AGENT => (
                    SMSVOICE_RCS_AGENT_ID_PREFIX,
                    SMSVOICE_RCS_AGENT_PATH,
                    SMSVOICE_RCS_AGENT_ID_ATTRIBUTE,
                ),
                SMSVOICE_REGISTRATION => (
                    SMSVOICE_REGISTRATION_ID_PREFIX,
                    SMSVOICE_REGISTRATION_PATH,
                    SMSVOICE_REGISTRATION_ID_ATTRIBUTE,
                ),
                _ => (
                    SMSVOICE_REGISTRATION_ATTACHMENT_ID_PREFIX,
                    SMSVOICE_REGISTRATION_ATTACHMENT_PATH,
                    SMSVOICE_REGISTRATION_ATTACHMENT_ID_ATTRIBUTE,
                ),
            };
            let id = format!(
                "{prefix}{}",
                derived_digits(resource_type, name, SMSVOICE_ID_HEX_DIGITS, Alphabet::Lower)
            );
            attributes.insert(
                SMSVOICE_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    SMSVOICE_ARN_NAMESPACE,
                    region,
                    &format!("{path}/{id}"),
                ),
            );
            attributes.insert(id_attribute.to_string(), id.clone());
            (id, attributes)
        }
        // Amazon GameLift Servers' own control plane: the custom game BUILD an
        // `AWS::GameLift::Build` declares and the Realtime SCRIPT an `AWS::GameLift::Script`
        // declares. "Ref returns the build ID" / "the script ID" (each type's primary
        // identifier); Fn::GetAtt reads that id and the `Arn` built around it
        // ([`GAMELIFT_BUILD_ATTRIBUTES`], [`GAMELIFT_SCRIPT_ATTRIBUTES`]). That service MINTS
        // the identity — neither `CreateBuild` nor `CreateScript` takes an identifier for the
        // resource, and each answers the `build-…`/`script-…` id it drew — so the id here is a
        // STAND-IN of that form with the ARN built around it, and `super::provisioning`
        // re-points both at what the create really answered
        // ([`super::provisioner::Provisioner::GameLiftBuild`],
        // [`super::provisioner::Provisioner::GameLiftScript`]).
        GAMELIFT_BUILD | GAMELIFT_SCRIPT => {
            let (prefix, path, id_attribute) = match resource_type {
                GAMELIFT_BUILD => (
                    GAMELIFT_BUILD_ID_PREFIX,
                    GAMELIFT_BUILD_PATH,
                    GAMELIFT_BUILD_ID_ATTRIBUTE,
                ),
                _ => (
                    GAMELIFT_SCRIPT_ID_PREFIX,
                    GAMELIFT_SCRIPT_PATH,
                    GAMELIFT_ID_ATTRIBUTE,
                ),
            };
            let id = format!("{prefix}{}", generated_uuid(resource_type, name));
            attributes.insert(
                GAMELIFT_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    GAMELIFT_ARN_NAMESPACE,
                    region,
                    &format!("{path}/{id}"),
                ),
            );
            attributes.insert(id_attribute.to_string(), id.clone());
            (id, attributes)
        }
        // The six other Amazon GameLift Servers types — the game-hosting ESTATE a template
        // deploys beside that code — whose rows live beside each other
        // ([`gamelift_estate`]) rather than inline here.
        GAMELIFT_ALIAS
        | GAMELIFT_LOCATION
        | GAMELIFT_FLEET
        | GAMELIFT_GAME_SESSION_QUEUE
        | GAMELIFT_MATCHMAKING_RULE_SET
        | GAMELIFT_MATCHMAKING_CONFIGURATION => {
            gamelift_estate::gamelift_estate_return_values(resource_type, name, region, attributes)
        }
        // IoT SiteWise's own control plane: the asset model an `AWS::IoTSiteWise::AssetModel`
        // declares. "Ref returns the asset model id" (the type's primary identifier);
        // Fn::GetAtt reads `AssetModelArn` and `AssetModelId`. That service MINTS the id —
        // `CreateAssetModel` takes no identifier for the model and answers the `assetModelId`
        // it drew (a `UUID`) with the `asset-model/<id>` ARN built around it — so the id and
        // the ARN here are STAND-INS of that form, re-pointed at what the create really
        // answered ([`super::provisioner::Provisioner::IotSiteWiseAssetModel`]).
        IOTSITEWISE_ASSET_MODEL => {
            let asset_model_id = generated_uuid(resource_type, name);
            attributes.insert(
                IOTSITEWISE_ASSET_MODEL_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    IOTSITEWISE_ARN_NAMESPACE,
                    region,
                    &format!("{IOTSITEWISE_ASSET_MODEL_PATH}/{asset_model_id}"),
                ),
            );
            attributes.insert(
                IOTSITEWISE_ASSET_MODEL_ID_ATTRIBUTE.to_string(),
                asset_model_id.clone(),
            );
            (asset_model_id, attributes)
        }
        // AWS IoT Core Device Advisor's own control plane: the test suite an
        // `AWS::IoTCoreDeviceAdvisor::SuiteDefinition` declares. "Ref returns the suite
        // definition id" (the type's primary identifier); Fn::GetAtt reads
        // `SuiteDefinitionArn`, `SuiteDefinitionId` and `SuiteDefinitionVersion`. That service
        // MINTS the id — `CreateSuiteDefinition` takes no identifier for the suite and answers
        // the `suiteDefinitionId` it drew (a `UUID`, `@length 12..36`) with the
        // `suitedefinition/<id>` ARN built around it — so the id and the ARN here are
        // STAND-INS of that form, and the VERSION label is that service's own to keep; all
        // three are re-pointed at what the create really answered
        // ([`super::provisioner::Provisioner::IotCoreDeviceAdvisorSuiteDefinition`]).
        IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION => {
            let suite_definition_id = generated_uuid(resource_type, name);
            let arn = ::emulator_server::emulator_arn(
                IOT_DEVICE_ADVISOR_ARN_NAMESPACE,
                region,
                &format!(
                    "{IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION_PATH}/{suite_definition_id}"
                ),
            );
            attributes.insert(
                IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION_ARN_ATTRIBUTE.to_string(),
                arn,
            );
            attributes.insert(
                IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION_ID_ATTRIBUTE.to_string(),
                suite_definition_id.clone(),
            );
            attributes.insert(
                IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION_VERSION_ATTRIBUTE.to_string(),
                service_assigned_document(
                    name,
                    IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION_VERSION_ATTRIBUTE,
                ),
            );
            (suite_definition_id, attributes)
        }
        // Backup Gateway's own control plane: the hypervisor an
        // `AWS::BackupGateway::Hypervisor` declares. "Ref returns the hypervisor ARN" (the
        // type's primary identifier); Fn::GetAtt reads `HypervisorArn`. That service MINTS
        // that ARN — `ImportHypervisorConfiguration` takes no identifier for the hypervisor
        // and answers the `HypervisorArn` it assigned, whose resource path carries an id of
        // its own form (`ServerArn`:
        // `^arn:(aws|aws-cn|aws-us-gov):backup-gateway(:[a-zA-Z-0-9]+){3}\/[a-zA-Z-0-9]+$`) —
        // so the value here is a STAND-IN of that form, which `super::provisioning` re-points
        // at the ARN the import really answered
        // ([`super::provisioner::Provisioner::BackupGatewayHypervisor`]).
        BACKUP_GATEWAY_HYPERVISOR => {
            let arn = ::emulator_server::emulator_arn(
                BACKUP_GATEWAY_ARN_NAMESPACE,
                region,
                &format!(
                    "{BACKUP_GATEWAY_HYPERVISOR_PATH}/{BACKUP_GATEWAY_HYPERVISOR_ID_PREFIX}{}",
                    service_assigned_label(
                        BACKUP_GATEWAY_HYPERVISOR_ID_SALT,
                        name,
                        BACKUP_GATEWAY_HYPERVISOR_ID_DIGITS,
                    )
                ),
            );
            attributes.insert("HypervisorArn".to_string(), arn.clone());
            (arn, attributes)
        }
        // IAM Access Analyzer's own control plane: the analyzer an `AWS::AccessAnalyzer::Analyzer`
        // declares. "Ref returns the ARN of the analyzer" (the type's primary identifier); Fn::GetAtt
        // reads `Arn`. That ARN is built around the NAME the declaration states — the name every
        // call of that service on an analyzer takes — so it is a value these naming rules compute
        // rather than a stand-in: the create answers the same ARN, both being built from the one
        // account id this emulator mints.
        access_analyzer::ACCESSANALYZER_ANALYZER => {
            let arn = access_analyzer::analyzer_arn(region, name);
            attributes.insert(
                access_analyzer::ACCESS_ANALYZER_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // The archive rule of such an analyzer, which an `AWS::AccessAnalyzer::ArchiveRule`
        // declares. A rule is a resource OF the analyzer — every call of that service on one
        // binds the analyzer as its URI label beside the rule's own name — so its identity is
        // the analyzer's ARN with the rule's name beneath it, over the analyzer the declaration
        // names (by name, or as the ARN a `Ref` of a declared analyzer resolves to). Its two
        // INSTANTS are that service's clock, so what the rules give the resource is a stand-in
        // ([`service_assigned_document`]) that `super::provisioning` re-points at what that
        // service reported for the rule
        // ([`super::provisioner::Provisioner::AccessAnalyzerResource`]).
        access_analyzer::ACCESSANALYZER_ARCHIVE_RULE => {
            let declared_analyzer = properties
                .get(access_analyzer::ANALYZER_NAME_PROPERTY)
                .and_then(|value| text(value, scope, 0, budget))
                .unwrap_or_default();
            let arn = access_analyzer::archive_rule_arn(
                region,
                access_analyzer::declared_analyzer_name(&declared_analyzer),
                name,
            );
            attributes.insert(
                access_analyzer::ACCESS_ANALYZER_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            for instant in [
                access_analyzer::ARCHIVE_RULE_CREATED_AT_ATTRIBUTE,
                access_analyzer::ARCHIVE_RULE_UPDATED_AT_ATTRIBUTE,
            ] {
                attributes.insert(
                    instant.to_string(),
                    service_assigned_document(name, instant),
                );
            }
            (arn, attributes)
        }
        // AWS Network Security Manager's own control plane: the rule, the template, the
        // policy and the scope an `AWS::NetworkSecurityManager::*` declares. "Ref returns the
        // ARN" of the entity — each type's primary identifier, and the `…Identifier` every
        // call of that service on one takes (its ARN member carries the model's own
        // `resourceIdentifier`) — and `Fn::GetAtt` reads that ARN, the id inside it and the
        // entity's own status ([`NETWORK_SECURITY_MANAGER_RULE_ATTRIBUTES`] and its siblings).
        // That service ASSIGNS all three: each create takes no identifier for the entity and
        // answers the `…Id` it assigned (`^[a-z0-9]{1,64}$`) with the ARN built around it, and
        // only it can state the entity's status, so the values here are STAND-INS of the forms
        // its own model fixes, which `super::provisioning` re-points at what the create really
        // answered ([`super::provisioner::Provisioner::NetworkSecurityManagerEntity`]).
        NETWORK_SECURITY_MANAGER_RULE
        | NETWORK_SECURITY_MANAGER_TEMPLATE
        | NETWORK_SECURITY_MANAGER_POLICY
        | NETWORK_SECURITY_MANAGER_SCOPE => {
            let (path, arn_attribute, id_attribute) = match resource_type {
                NETWORK_SECURITY_MANAGER_TEMPLATE => (
                    NETWORK_SECURITY_MANAGER_TEMPLATE_PATH,
                    "TemplateArn",
                    "TemplateId",
                ),
                NETWORK_SECURITY_MANAGER_POLICY => (
                    NETWORK_SECURITY_MANAGER_POLICY_PATH,
                    "PolicyArn",
                    "PolicyId",
                ),
                NETWORK_SECURITY_MANAGER_SCOPE => {
                    (NETWORK_SECURITY_MANAGER_SCOPE_PATH, "ScopeArn", "ScopeId")
                }
                // The RULE, which is the fourth of the four types this arm serves.
                _ => (NETWORK_SECURITY_MANAGER_RULE_PATH, "RuleArn", "RuleId"),
            };
            let id =
                service_assigned_label(resource_type, name, NETWORK_SECURITY_MANAGER_ID_DIGITS);
            let arn = ::emulator_server::emulator_arn(
                NETWORK_SECURITY_MANAGER_ARN_NAMESPACE,
                region,
                &format!("{path}/{id}"),
            );
            attributes.insert(arn_attribute.to_string(), arn.clone());
            attributes.insert(id_attribute.to_string(), id);
            let status = NETWORK_SECURITY_MANAGER_STATUS_ATTRIBUTE;
            attributes.insert(status.to_string(), service_assigned_document(name, status));
            (arn, attributes)
        }
        // Recycle Bin's own control plane: the retention rule an `AWS::Rbin::Rule` declares.
        // "Ref returns the rule ARN" (the type's primary identifier); Fn::GetAtt reads `Arn`,
        // `Identifier` and `LockState`. That service MINTS the identifier —
        // `CreateRule` takes none and answers the `Identifier` it assigned
        // (`^[0-9a-zA-Z]{11}$`) with the `RuleArn` built around it — so the two values here
        // are STAND-INS of the forms its own model fixes, which `super::provisioning`
        // re-points at what the create really answered
        // ([`super::provisioner::Provisioner::RbinRule`]). The lock state follows from the
        // declaration: a rule declared with a lock configuration is created locked, and one
        // declared without it has never been locked, which this type publishes as the
        // `unlocked` state that denotes.
        RBIN_RULE => {
            let identifier =
                service_assigned_label(RBIN_RULE_ID_SALT, name, RBIN_RULE_ID_DIGITS);
            let arn = ::emulator_server::emulator_arn(
                RBIN_ARN_NAMESPACE,
                region,
                &format!("{RBIN_RULE_PATH}/{identifier}"),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert("Identifier".to_string(), identifier);
            attributes.insert(
                "LockState".to_string(),
                crate::state::provisioner::rbin_rules::declared_lock_state(properties)
                    .to_string(),
            );
            (arn, attributes)
        }
        // AWS Resource Access Manager's own control plane: the resource share an
        // `AWS::RAM::ResourceShare` declares and the customer managed permission an
        // `AWS::RAM::Permission` declares. "Ref returns the resource share ARN" and "Ref
        // returns the permission ARN" (each type's primary identifier), with `Fn::GetAtt`
        // reading the attributes [`RAM_RESOURCE_SHARE_ATTRIBUTES`] and
        // [`RAM_PERMISSION_ATTRIBUTES`] name. The share's ARN carries an id that service MINTS
        // — `CreateResourceShare` takes none and answers the `resource-share/<uuid>` ARN it
        // built — so the value here is a STAND-IN of that form, which `super::provisioning`
        // re-points at what the create really answered
        // ([`super::provisioner::Provisioner::RamResourceShare`]). A permission's ARN carries
        // the NAME the declaration states, which is how RAM keys one ("the name must be unique
        // within the Amazon Web Services Region", `CreatePermission$name`), so this is the ARN
        // that service mints; the version, the kind and the resource-type-default flag follow
        // from what a create of a customer managed permission answers, which the deployment
        // then re-points at that service's own report.
        ram::RAM_RESOURCE_SHARE => {
            let arn = ::emulator_server::emulator_arn(
                ram::RAM_ARN_NAMESPACE,
                region,
                &format!(
                    "{}/{}",
                    ram::RAM_RESOURCE_SHARE_ARN_PATH,
                    generated_uuid(resource_type, name)
                ),
            );
            attributes.insert(ram::ARN_ATTRIBUTE.to_string(), arn.clone());
            (arn, attributes)
        }
        ram::RAM_PERMISSION => {
            let permission_name = declared_or(properties, "Name", name, scope, budget);
            let arn = ::emulator_server::emulator_arn(
                ram::RAM_ARN_NAMESPACE,
                region,
                &format!("{}/{permission_name}", ram::RAM_PERMISSION_ARN_PATH),
            );
            attributes.insert(ram::ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(
                ram::VERSION_ATTRIBUTE.to_string(),
                ram::RAM_FIRST_PERMISSION_VERSION.to_string(),
            );
            attributes.insert(
                ram::PERMISSION_TYPE_ATTRIBUTE.to_string(),
                ram::RAM_PERMISSION_TYPE_CUSTOMER_MANAGED.to_string(),
            );
            attributes.insert(
                ram::IS_RESOURCE_TYPE_DEFAULT_ATTRIBUTE.to_string(),
                ram::RAM_PERMISSION_NOT_RESOURCE_TYPE_DEFAULT.to_string(),
            );
            (arn, attributes)
        }
        // AWS HealthOmics' own control plane: the run group an `AWS::Omics::RunGroup` declares.
        // "Ref returns the run group id" — the `id` every call of that service on a group takes
        // — and `Fn::GetAtt` reads [`OMICS_RUN_GROUP_ATTRIBUTES`]. That service MINTS the id:
        // `CreateRunGroup` takes no identifier for the group and answers the `id` it assigned
        // (a `RunGroupId`, `^[0-9]+$`) with the `RunGroupArn` built around it, so the two values
        // here are STAND-INS of the forms its own model fixes, and the INSTANT it recorded the
        // group at is its own clock — all three of which `super::provisioning` re-points at
        // what that service reported for the group
        // ([`super::provisioner::Provisioner::OmicsRunGroup`]).
        OMICS_RUN_GROUP => {
            let id = derived_over(
                OMICS_RUN_GROUP_ID_SALT,
                name,
                OMICS_RUN_GROUP_ID_DIGITS,
                OMICS_RUN_GROUP_ID_ALPHABET,
            );
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    OMICS_ARN_NAMESPACE,
                    region,
                    &format!("{OMICS_RUN_GROUP_PATH}/{id}"),
                ),
            );
            attributes.insert(
                OMICS_RUN_GROUP_CREATION_TIME_ATTRIBUTE.to_string(),
                service_assigned_document(name, OMICS_RUN_GROUP_CREATION_TIME_ATTRIBUTE),
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // The five other AWS HealthOmics types, whose rows live in a file of their own
        // ([`super::omics_resources`]) rather than inline here.
        omics::OMICS_REFERENCE_STORE | omics::OMICS_SEQUENCE_STORE | omics::OMICS_RUN_CACHE
        | omics::OMICS_WORKFLOW | omics::OMICS_WORKFLOW_VERSION => super::omics_resources::row(
            resource_type, properties, region, name, scope, budget, attributes,
        ),
        // The five AWS Network Manager OBJECT types, whose rows live beside each other
        // ([`network_manager`]) rather than inline here.
        networkmanager::NETWORKMANAGER_GLOBAL_NETWORK
        | networkmanager::NETWORKMANAGER_SITE
        | networkmanager::NETWORKMANAGER_DEVICE
        | networkmanager::NETWORKMANAGER_LINK
        | networkmanager::NETWORKMANAGER_CONNECTION => {
            network_manager::row(resource_type, name, properties, scope, budget, attributes)
        }
        // Amazon Data Lifecycle Manager's own control plane: the lifecycle policy an
        // `AWS::DLM::LifecyclePolicy` declares. "Ref returns the policy id" — the `PolicyId`
        // every call of that service on a policy takes — and `Fn::GetAtt` reads `Arn`. That
        // service MINTS the id: `CreateLifecyclePolicy` takes no identifier for the policy and
        // answers the `PolicyId` it assigned (`^policy-[a-f0-9]+$`), with the `PolicyArn` built
        // around it, so the two values here are STAND-INS of the forms its own model fixes,
        // which `super::provisioning` re-points at what that service really answered
        // ([`super::provisioner::Provisioner::DlmLifecyclePolicy`]).
        DLM_LIFECYCLE_POLICY => {
            let id = generated_service_id(DLM_POLICY_ID_PREFIX, name, DLM_POLICY_ID_DIGITS);
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    DLM_ARN_NAMESPACE,
                    region,
                    &format!("{DLM_LIFECYCLE_POLICY_PATH}/{id}"),
                ),
            );
            (id, attributes)
        }
        // Neptune Analytics' own control plane: the graph an `AWS::NeptuneGraph::Graph`
        // declares and the snapshot an `AWS::NeptuneGraph::GraphSnapshot` declares, whose rows
        // live beside each other ([`neptune_graph`]) rather than inline here.
        NEPTUNE_GRAPH_GRAPH => neptune_graph::graph(region, name, attributes),
        NEPTUNE_GRAPH_GRAPH_SNAPSHOT => neptune_graph::snapshot(region, name, attributes),
        // Amazon Detective's own control plane: the behavior graph an `AWS::Detective::Graph`
        // declares, whose row lives beside that family's own naming ([`detective`]) rather than
        // inline here.
        DETECTIVE_GRAPH => detective::row(region, name, attributes),
        // ARC Region Switch's own control plane: the PLAN an `AWS::ARCRegionSwitch::Plan`
        // declares, whose identity is the ARN that service minted — carried beside the rest of
        // its own naming ([`arc_region_switch`]) rather than inline here.
        crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN => {
            arc_region_switch::plan_return_values(name, attributes)
        }
        // AWS CodeConnections' own control plane: the CONNECTION an
        // `AWS::CodeConnections::Connection` declares and the HOST an `AWS::CodeConnections::Host`
        // declares, whose identity is in each case the ARN that service minted — carried beside
        // the rest of their own naming ([`codeconnections`]) rather than inline here, the
        // connection of that API's EARLIER endpoint with them.
        crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION
        | crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST
        | crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION => {
            codeconnections::codeconnections_return_values(resource_type, region, name, attributes)
        }
        // AWS Auto Scaling's own control plane: the SCALING PLAN an
        // `AWS::AutoScalingPlans::ScalingPlan` declares ([`autoscaling_plans`]).
        crate::state::provisioner::autoscaling_plans::AUTOSCALING_PLANS_SCALING_PLAN => {
            autoscaling_plans::scaling_plan_return_values(region, name, attributes)
        }

        // Amazon Redshift Serverless' own control plane: the namespace an
        // `AWS::RedshiftServerless::Namespace` declares, the compute of one an
        // `AWS::RedshiftServerless::Workgroup` declares and the backup of one an
        // `AWS::RedshiftServerless::Snapshot` declares. Each type's "Ref returns" the resource's
        // NAME — the `namespaceName`, `workgroupName` and `snapshotName` every call of that
        // service on the resource takes — which is the physical id these naming rules already
        // computed, so that is what each arm answers.
        //
        // Everything each type publishes beside that name is a value only that service can
        // produce: the ids and ARNs it mints, the endpoint it serves a workgroup on, the sizes
        // it measures for a snapshot, the instants of its clock and the status it reports the
        // resource in. So every one of them is a STAND-IN here
        // ([`service_assigned_document`]), which `super::provisioning` re-points at what the
        // create — and that service's own report of the resource once it is up — really
        // answered ([`super::provisioner::Provisioner::RedshiftServerlessNamespace`] and its
        // two siblings). The one exception is the attribute that carries the resource's own
        // NAME, which IS the name the declaration asked for.
        redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE => (
            name.to_string(),
            redshift_serverless_attributes(
                name,
                redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE_ATTRIBUTE_NAMES,
                "Namespace.NamespaceName",
            ),
        ),
        redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP => (
            name.to_string(),
            redshift_serverless_attributes(
                name,
                redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP_ATTRIBUTE_NAMES,
                "Workgroup.WorkgroupName",
            ),
        ),
        redshift_serverless::REDSHIFT_SERVERLESS_SNAPSHOT => (
            name.to_string(),
            redshift_serverless_attributes(
                name,
                redshift_serverless::REDSHIFT_SERVERLESS_SNAPSHOT_ATTRIBUTE_NAMES,
                "Snapshot.SnapshotName",
            ),
        ),
        // Amazon AppFlow's own control plane: the connector profile an
        // `AWS::AppFlow::ConnectorProfile` declares. "Ref returns the connector profile name",
        // which is the handle every call of that service on a profile takes, so the physical id
        // is that name; `Fn::GetAtt` reads the ARN that service minted for the profile and the
        // handle it holds the profile's credentials under. Both are values only that service
        // produces, so each is a STAND-IN here, which `super::provisioning` re-points at what
        // that service really reported
        // ([`super::provisioner::Provisioner::AppFlowConnectorProfile`]).
        appflow_connector_profiles::APPFLOW_CONNECTOR_PROFILE => {
            for attribute in appflow_connector_profiles::CONNECTOR_PROFILE_ATTRIBUTE_NAMES {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // The same service's FLOW, which an `AWS::AppFlow::Flow` declares. "Ref returns the flow
        // name", which is the handle every call of that service on a flow takes, so the physical
        // id is that name; `Fn::GetAtt FlowArn` reads the ARN AppFlow minted for the flow. That
        // ARN is `flow/<name>` under that service's own ARN namespace — the same ARN it mints
        // (`flow_arn` in its own state module), since both are built from the one account id
        // this emulator mints and the flow's name — and `super::provisioning` re-points it at
        // what that service really answered
        // ([`super::provisioner::Provisioner::AppFlowFlow`]).
        appflow_flows::APPFLOW_FLOW => {
            attributes.insert(
                appflow_flows::FLOW_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    appflow_flows::APPFLOW_ARN_NAMESPACE,
                    region,
                    &format!("{}/{name}", appflow_flows::FLOW_ARN_PATH),
                ),
            );
            (name.to_string(), attributes)
        }
        appflow_connectors::APPFLOW_CONNECTOR => appflow_connectors::row(region, name, attributes),
        internetmonitor_monitors::INTERNETMONITOR_MONITOR => {
            internetmonitor_monitors::row(region, name, attributes)
        }
        // AWS Deadline Cloud's own licensing plane: the licence endpoint an
        // `AWS::Deadline::LicenseEndpoint` declares and the metered product an
        // `AWS::Deadline::MeteredProduct` declares, whose rows live beside the arms that
        // provision them ([`deadline_resources`]) rather than inline here.
        deadline_resources::DEADLINE_LICENSE_ENDPOINT => {
            deadline_resources::license_endpoint_row(region, name, attributes)
        }
        deadline_resources::DEADLINE_METERED_PRODUCT => {
            deadline_resources::metered_product_row(region, name, properties, attributes)
        }
        // Amazon AppIntegrations' own control plane: the data integration an
        // `AWS::AppIntegrations::DataIntegration` declares. "Ref returns the DataIntegration Id"
        // — the type's primary identifier — and `Fn::GetAtt` reads the ARN built around that id
        // under `DataIntegrationArn` beside the `Id` itself.
        //
        // That service MINTS both: `CreateDataIntegration` takes the integration's name, its
        // key and its source and no identifier at all, and answers the `Id` it assigned (a
        // `UUID`) with the `Arn` built around it — `data-integration/<id>` under that service's
        // own ARN namespace. So the values here are STAND-INS of those forms, which
        // `super::provisioning` re-points at what the create really answered
        // ([`super::provisioner::Provisioner::AppIntegrationsDataIntegration`]).
        appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION => {
            let id = generated_uuid(resource_type, name);
            let arn = ::emulator_server::emulator_arn(
                APPINTEGRATIONS_ARN_NAMESPACE,
                region,
                &format!("{APPINTEGRATIONS_DATA_INTEGRATION_PATH}/{id}"),
            );
            attributes.insert(
                appintegrations_data_integrations::DATA_INTEGRATION_ARN_ATTRIBUTE.to_string(),
                arn,
            );
            attributes.insert(
                appintegrations_data_integrations::DATA_INTEGRATION_ID_ATTRIBUTE.to_string(),
                id.clone(),
            );
            (id, attributes)
        }
        // The same service's APPLICATION and EVENT INTEGRATION, which an
        // `AWS::AppIntegrations::Application` and an `AWS::AppIntegrations::EventIntegration`
        // declare. Both stand-ins are computed in one place
        // ([`appintegrations_stand_in`] says what each publishes), so this match's own frame
        // carries neither.
        appintegrations_resources::APPINTEGRATIONS_APPLICATION
        | appintegrations_resources::APPINTEGRATIONS_EVENT_INTEGRATION => {
            appintegrations_stand_in(resource_type, name, region, attributes)
        }
        // AWS Amplify's own control plane: the app an `AWS::Amplify::App` declares. "Ref
        // returns the ARN of the app"; `Fn::GetAtt` reads [`AMPLIFY_APP_ATTRIBUTES`]. Every
        // one of those is a value only that service can produce — the `appId` it mints, the
        // ARN built around it, the default domain it serves the app's branches under, and the
        // name as it records it — so each is a STAND-IN here, which `super::provisioning`
        // re-points at what the create really answered
        // ([`super::provisioner::Provisioner::AmplifyApp`]).
        AMPLIFY_APP => {
            for attribute in AMPLIFY_APP_ATTRIBUTES {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (
                service_assigned_document(name, APP_ARN_STAND_IN_ATTRIBUTE),
                attributes,
            )
        }
        // AWS Amplify's own control plane: the BRANCH an `AWS::Amplify::Branch` declares. "Ref
        // returns the ARN of the branch"; `Fn::GetAtt` reads [`AMPLIFY_BRANCH_ATTRIBUTES`]. That
        // ARN is built around the `appId` AWS Amplify minted for the app the branch belongs to,
        // so it is a STAND-IN here, which `super::provisioning` re-points at what the create
        // really answered ([`super::provisioner::Provisioner::AmplifyBranch`]). The branch's
        // NAME is the declaration's own, which is this resource's physical name.
        AMPLIFY_BRANCH => {
            let arn = service_assigned_document(name, BRANCH_ARN_STAND_IN_ATTRIBUTE);
            attributes.insert(BRANCH_ARN_STAND_IN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(BRANCH_NAME_STAND_IN_ATTRIBUTE.to_string(), name.to_string());
            (arn, attributes)
        }
        // Amplify UI Builder's own control plane: the component, the form or the theme an
        // `AWS::AmplifyUIBuilder::{Component,Form,Theme}` declares. The type's primary
        // identifier is the TRIPLE its own resource shape is identified by — the app, the
        // environment and the id — so "Ref returns" that triple joined with
        // [`COMPOSITE_IDENTITY_SEPARATOR`] ([`amplifyuibuilder_identity`]), which is also the
        // resource's physical id; `Fn::GetAtt` reads the three parts
        // ([`AMPLIFYUIBUILDER_ATTRIBUTES`]) and, for a component and a theme, the two instants
        // their structures carry read-only.
        //
        // That service MINTS the id — each create takes the app and the environment as URI
        // labels and the entity's name in its payload, takes no identifier, and answers the
        // `Uuid` it assigned, which is what every call on the entity is addressed by — so the
        // id here, and the identity built around it, are STAND-INS, which
        // `super::provisioning` re-points at what the create really answered
        // ([`super::provisioner::Provisioner::AmplifyUiBuilderComponent`] and its two
        // siblings). The app and the environment are the declaration's own values, reported as
        // the entity itself reports them.
        AMPLIFYUIBUILDER_COMPONENT | AMPLIFYUIBUILDER_FORM | AMPLIFYUIBUILDER_THEME => {
            let id = generated_uuid(resource_type, name);
            for property in [AMPLIFYUIBUILDER_APP_ID, AMPLIFYUIBUILDER_ENVIRONMENT_NAME] {
                if let Some(value) = properties
                    .get(property)
                    .and_then(|value| text(value, scope, 0, budget))
                {
                    attributes.insert(property.to_string(), value);
                }
            }
            attributes.insert(AMPLIFYUIBUILDER_ID_ATTRIBUTE.to_string(), id.clone());
            if resource_type != AMPLIFYUIBUILDER_FORM {
                for attribute in AMPLIFYUIBUILDER_INSTANT_ATTRIBUTES {
                    attributes.insert(
                        (*attribute).to_string(),
                        service_assigned_document(name, attribute),
                    );
                }
            }
            let identity = amplifyuibuilder_identity(
                attributes
                    .get(AMPLIFYUIBUILDER_APP_ID)
                    .map(String::as_str)
                    .unwrap_or_default(),
                attributes
                    .get(AMPLIFYUIBUILDER_ENVIRONMENT_NAME)
                    .map(String::as_str)
                    .unwrap_or_default(),
                &id,
            );
            (identity, attributes)
        }
        // AWS AppConfig's rollout: the configuration content an
        // `AWS::AppConfig::HostedConfigurationVersion` hosts for a profile, and the
        // `AWS::AppConfig::Deployment` that rolls one version of it into an environment. A hosted
        // version's `Ref` returns the `VersionNumber` AppConfig MINTS for the content —
        // `CreateHostedConfigurationVersion` answers it — and a deployment's the triple its own
        // API addresses one rollout by ([`appconfig_rollout_identity`]), ending in the
        // `DeploymentNumber` `StartDeployment` allocated. Both are that service's to mint, so the
        // identity and the attributes read off it are STAND-INS here, which
        // `super::provisioning` re-points at what each create really answered
        // ([`crate::state::provisioning::appconfig_rollout`], and
        // [`identity_is_service_assigned`] names both types). `Fn::GetAtt` reads that number,
        // and for a deployment the `State` AppConfig reports the rollout in, which only that
        // service produces.
        APPCONFIG_HOSTED_CONFIGURATION_VERSION => {
            attributes.insert(
                APPCONFIG_VERSION_NUMBER_ATTRIBUTE.to_string(),
                service_assigned_document(name, APPCONFIG_VERSION_NUMBER_ATTRIBUTE),
            );
            (name.to_string(), attributes)
        }
        APPCONFIG_DEPLOYMENT => {
            for attribute in APPCONFIG_DEPLOYMENT_ATTRIBUTES {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // AWS AppConfig's EXPERIMENT RUN, which is in that same position: the `Run` number
        // `StartExperimentRun` issues and the `Status` it reports the run in are both that
        // service's, so the identity and the two attributes here are STAND-INS which
        // `super::provisioning` re-points at what the start really answered
        // ([`crate::state::provisioning::appconfig_experiment_run`], and
        // [`identity_is_service_assigned`] names the type).
        APPCONFIG_EXPERIMENT_RUN => {
            for attribute in APPCONFIG_EXPERIMENT_RUN_ATTRIBUTES {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // Amazon Managed Workflows for Apache Airflow's own control plane: the environment an
        // `AWS::MWAA::Environment` declares. "Ref returns the name of the Amazon MWAA
        // environment", which is the handle every Amazon MWAA operation on one takes, so the
        // physical id is that name; Fn::GetAtt reads the ten values
        // [`MWAA_ENVIRONMENT_ATTRIBUTES`] names. The ARN is the one of them these rules can
        // compute — both this and that service build it from the one account id this emulator
        // mints and the environment's name (`environment_arn` in its own state module) — and
        // every other is a value only Amazon MWAA produces, so each stands in until
        // `super::provisioning` has reported what that service really answered
        // ([`super::provisioner::Provisioner::MwaaEnvironment`]).
        MWAA_ENVIRONMENT => {
            attributes.insert(
                MWAA_ENVIRONMENT_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    MWAA_ARN_NAMESPACE,
                    region,
                    &format!("{MWAA_ENVIRONMENT_PATH}/{name}"),
                ),
            );
            for attribute in MWAA_ENVIRONMENT_ATTRIBUTES
                .iter()
                .filter(|attribute| **attribute != MWAA_ENVIRONMENT_ARN_ATTRIBUTE)
            {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // Amazon Kinesis Video Streams' own control plane: the video stream an
        // `AWS::KinesisVideo::Stream` declares and the signaling channel an
        // `AWS::KinesisVideo::SignalingChannel` declares. "Ref returns the stream name" /
        // "Ref returns the channel name", which is the handle every call of that service on the
        // resource takes, so the physical id is that name; `Fn::GetAtt` reads the one value
        // [`KINESISVIDEO_ATTRIBUTES`] names. That ARN is the owning service's own — its last
        // segment is the instant that service recorded the resource at — so the value here is a
        // STAND-IN of the form its own model fixes, which `super::provisioning` re-points at
        // what the create really answered
        // ([`super::provisioner::Provisioner::KinesisVideoResource`]).
        KINESISVIDEO_STREAM | KINESISVIDEO_SIGNALING_CHANNEL => {
            let path = match resource_type {
                KINESISVIDEO_SIGNALING_CHANNEL => KINESISVIDEO_CHANNEL_PATH,
                // The STREAM, which is the second of the two types this arm serves.
                _ => KINESISVIDEO_STREAM_PATH,
            };
            let recorded_at = derived_over(
                KINESISVIDEO_ARN_INSTANT_SALT,
                name,
                KINESISVIDEO_ARN_INSTANT_DIGITS,
                KINESISVIDEO_ARN_INSTANT_ALPHABET,
            );
            attributes.insert(
                KINESISVIDEO_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    KINESISVIDEO_ARN_NAMESPACE,
                    region,
                    &format!("{path}/{name}/{recorded_at}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // Amazon Connect Customer Profiles' own control plane: the domain an
        // `AWS::CustomerProfiles::Domain` declares. "Ref returns the DomainName", which is the
        // handle every operation on a domain takes, so the physical id is that name; Fn::GetAtt
        // reads the seven values [`CUSTOMER_PROFILES_DOMAIN_ATTRIBUTES`] names, every one of
        // which is a read-only value only that service produces — the instants it recorded, the
        // status its rule-based matching configuration is in and the counts it keeps over the
        // domain's data — so each stands in until `super::provisioning` has reported what that
        // service really answered
        // ([`super::provisioner::Provisioner::CustomerProfilesDomain`]).
        CUSTOMER_PROFILES_DOMAIN => {
            for attribute in CUSTOMER_PROFILES_DOMAIN_ATTRIBUTES {
                attributes.insert(
                    (*attribute).to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // Amazon Connect Cases' own control plane: the case domain an `AWS::Cases::Domain`
        // declares, the template, the case and the related item beneath it. Each type's `Ref`
        // returns the ARN that service minted for the resource — the type's primary identifier
        // — and `Fn::GetAtt` reads that ARN beside the identifier it is built around (a
        // domain's status among them).
        //
        // That service MINTS every one of those identifiers: each create takes the identifiers
        // of the resources ABOVE the one it makes and no identifier of its own, and answers the
        // id it assigned with the ARN built around it. So the values here are STAND-INS of
        // those forms, over the parents the declaration names, which `super::provisioning`
        // re-points at what the create really answered
        // ([`super::provisioner::Provisioner::CasesResource`]).
        other if cases::resource_of(other).is_some() => {
            cases_rows::row(other, resource_type, region, name, properties, scope, budget)
        }
        // "Ref returns the name"; Fn::GetAtt: Name, WorkloadIdentityArn. A workload
        // identity is named, not id'd: `CreateWorkloadIdentity` takes a `name`
        // (`^[A-Za-z0-9_.-]+$`) and answers that name plus the ARN, whose shape the model
        // leaves unpatterned, so it is built in this service's own ARN form.
        "AWS::BedrockAgentCore::WorkloadIdentity" => {
            let arn = ::emulator_server::emulator_arn(
                AGENTCORE_ARN_SERVICE,
                region,
                &format!("workload-identity-directory/default/workload-identity/{name}"),
            );
            attributes.insert("Name".to_string(), name.to_string());
            attributes.insert("WorkloadIdentityArn".to_string(), arn);
            (name.to_string(), attributes)
        }
        // "Ref returns the app monitor name"; Fn::GetAtt: Id ("The unique ID of the new
        // app monitor"). CloudWatch RUM ASSIGNS that id — the template cannot name it —
        // and its form is fixed by RUM's own Smithy model: `AppMonitorId` is
        // `^[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}$`,
        // `length 36..36`, so the resource reports an identifier of THAT form rather than
        // CloudFormation's `<stack>-<logical id>-<unique id>` name (the same case
        // AWS::Transfer::Server is in above).
        "AWS::RUM::AppMonitor" => {
            attributes.insert("Id".to_string(), generated_uuid("rum/appmonitor", name));
            (name.to_string(), attributes)
        }
        crate::state::provisioning::workspaces_resources::WORKSPACES_CONNECTION_ALIAS
        | crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP => {
            workspaces::row(resource_type, region, name, attributes)
        }
        // The ten AWS Elemental MediaConnect types this emulator provisions: each type's `Ref`
        // returns the ARN that service MINTS for the resource, so the values here are STAND-INS
        // of the forms its own ARN patterns fix, which `super::provisioning` re-points at what
        // the create really answered
        // ([`crate::state::provisioning::mediaconnect_resources`]).
        other if mediaconnect::kind_of(other).is_some() => {
            mediaconnect::row(other, region, name, properties, scope, budget, attributes)
        }
        // "Ref returns the association ID"; Fn::GetAtt: AssociationId. Systems Manager ASSIGNS
        // that id — `CreateAssociation` takes no identifier for the association, only the
        // document it applies and the targets it applies it to — so a declaration reports an
        // identifier of that service's own shape (the 8-4-4-4-12 hexadecimal its
        // `AssociationId` fixes) rather than the document `Name` or CloudFormation's
        // `<stack>-<logical id>-<unique id>`, neither of which any Systems Manager call on an
        // association would accept. The stand-in is a function of the STACK and the LOGICAL
        // ID rather than of the resource's name, because the name a declaration of this type
        // carries is the document's and two associations of one stack may apply the same
        // document; `super::provisioning` re-points it at the id the create really answered.
        SSM_ASSOCIATION => {
            let id = generated_uuid(
                resource_type,
                &format!("{}/{}", scope.stack.stack_id, declared.logical_id),
            );
            attributes.insert(SSM_ASSOCIATION_ID_ATTRIBUTE.to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the patch baseline ID"; Fn::GetAtt: Id. Systems Manager ASSIGNS that id
        // too — `CreatePatchBaseline` takes the name the baseline is CALLED by and no
        // identifier — so a declaration reports an identifier of that service's own shape
        // (`pb-` and 17 hexadecimal characters, which its `BaselineId` pattern admits) rather
        // than the `Name` the declaration states, which no Systems Manager call on a baseline
        // would accept. The stand-in is a function of the STACK and the LOGICAL ID for the
        // same reason the association's is — a declaration need state no name at all, and two
        // baselines of one stack may be called the same — and `super::provisioning` re-points
        // it at the id the create really answered.
        crate::state::provisioning::ssm_patch_baseline::SSM_PATCH_BASELINE => {
            let id = generated_service_id(
                SSM_PATCH_BASELINE_ID_PREFIX,
                &format!("{}/{}", scope.stack.stack_id, declared.logical_id),
                SSM_PATCH_BASELINE_ID_DIGITS,
            );
            attributes.insert(SSM_PATCH_BASELINE_ID_ATTRIBUTE.to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the alarm name"; Fn::GetAtt: Arn. A CloudWatch alarm's ARN spells
        // its resource with a COLON
        // (`arn:aws:cloudwatch:<region>:<account>:alarm:<alarm name>`), which is why the
        // type is catalogued rather than left to the uniform `<type>/<name>` convention.
        // A COMPOSITE alarm publishes the same two values, and its ARN spells its resource
        // the same way: "The ARN format of an alarm is
        // arn:aws:cloudwatch:Region:account-id:alarm:alarm-name", whichever kind of alarm it
        // is, so both types are catalogued in the one arm.
        "AWS::CloudWatch::Alarm"
        | crate::state::provisioner::cloudwatch_composite_alarms::CLOUDWATCH_COMPOSITE_ALARM => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn("cloudwatch", region, &format!("alarm:{name}")),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the name of the metric stream"; Fn::GetAtt: Arn, CreationDate,
        // LastUpdateDate, State. Only the ARN is a function of the resource's identity (a
        // metric stream's ARN spells its resource `metric-stream/<name>`, which is what
        // CloudWatch's own `PutMetricStream` answers); the other three are values the
        // OWNING service decides when it creates the stream — two instants of its clock and
        // the state its lifecycle is in — so each carries the stand-in a value only that
        // service can state carries until it has stated it
        // ([`service_assigned_document`]), and `super::provisioner` re-points all three at
        // what CloudWatch really reports for the stream.
        CLOUDWATCH_METRIC_STREAM => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    "cloudwatch",
                    region,
                    &format!("metric-stream/{name}"),
                ),
            );
            for attribute in ["CreationDate", "LastUpdateDate", "State"] {
                attributes.insert(
                    attribute.to_string(),
                    service_assigned_document(name, attribute),
                );
            }
            (name.to_string(), attributes)
        }
        // "Ref returns the experiment template ID"; Fn::GetAtt: Id. FIS ASSIGNS that id —
        // the type has no name property for a template to set — so a declaration reports an
        // identifier of FIS's own shape (its `EXT` prefix and its 12-character suffix, each
        // character one FIS's own minting admits) rather than CloudFormation's
        // `<stack>-<logical id>-<unique id>` name (the case AWS::Transfer::Server and
        // AWS::RUM::AppMonitor are in). The characters here are uppercase hexadecimal, a
        // subset of the base-36 alphabet FIS mints from: a stand-in, since this is also the
        // type `super::provisioning` creates in FIS itself, which reports the id IT minted
        // back over the `Id` attribute — and THAT id, not this one, is what the stack
        // reports for a resource FIS created.
        FIS_EXPERIMENT_TEMPLATE => {
            let id = format!(
                "{FIS_TEMPLATE_ID_PREFIX}{}",
                derived_digits(
                    FIS_TEMPLATE_ID_PREFIX,
                    name,
                    FIS_TEMPLATE_ID_DIGITS,
                    Alphabet::Upper,
                )
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the detector's id"; Fn::GetAtt: Id. GuardDuty ASSIGNS that id —
        // `CreateDetector` takes no identifier of any kind — so a declaration reports an
        // identifier of GuardDuty's own shape (32 lowercase hexadecimal characters) rather
        // than CloudFormation's `<stack>-<logical id>-<unique id>` name. This is also the
        // type `super::provisioning` creates in GuardDuty itself, which reports the id IT
        // minted back over the `Id` attribute — and THAT id, not this one, is what the stack
        // reports for a detector GuardDuty created.
        GUARDDUTY_DETECTOR => {
            let id = derived_digits(
                DETECTOR_ID_SALT,
                name,
                DETECTOR_ID_HEX_DIGITS,
                Alphabet::Lower,
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the IPSet's id"; Fn::GetAtt: Id. GuardDuty ASSIGNS that id —
        // `CreateIPSet` takes the list's name, format and location and answers with the
        // `ipSetId` it minted — so a declaration reports an identifier of GuardDuty's own
        // shape (32 lowercase hexadecimal characters, as a detector id is) rather than
        // CloudFormation's `<stack>-<logical id>-<unique id>` name, which no GuardDuty call
        // would accept as an `IpSetId`. This is also the type `super::provisioning` creates
        // in GuardDuty itself, which reports the id IT minted back over the `Id` attribute
        // — and THAT id, not this one, is what the stack reports for a list GuardDuty
        // created.
        GUARDDUTY_IP_SET => {
            let id = derived_digits(IP_SET_ID_SALT, name, DETECTOR_ID_HEX_DIGITS, Alphabet::Lower);
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the directory ID"; Fn::GetAtt: Alias and DnsIpAddresses, with a Simple
        // AD publishing DirectoryId beside them. Directory Service ASSIGNS that id — neither
        // `CreateMicrosoftAD` nor `CreateDirectory` takes an identifier, and the `Name` a
        // declaration states is the DNS name the directory answers for — so a declaration
        // reports an identifier of that service's own shape (`d-` and ten lowercase
        // hexadecimal characters) rather than that name, which no call of that service would
        // accept as a directory id. The ALIAS stands in as the id itself, which is what that
        // service reports for a directory no alias has been assigned to ("if no alias exists,
        // the alias is the directory identifier"). These are the types
        // `super::provisioning` creates in Directory Service itself, which reports the id IT
        // minted and the alias and DNS addresses it holds back over these attributes — and
        // THOSE, not these, are what the stack reports for a directory that service created.
        DIRECTORY_SERVICE_MICROSOFT_AD | DIRECTORY_SERVICE_SIMPLE_AD => {
            let id = format!(
                "{DIRECTORY_ID_PREFIX}{}",
                derived_digits(
                    DIRECTORY_ID_SALT,
                    name,
                    DIRECTORY_ID_HEX_DIGITS,
                    Alphabet::Lower,
                )
            );
            attributes.insert("Alias".to_string(), id.clone());
            if resource_type == DIRECTORY_SERVICE_SIMPLE_AD {
                attributes.insert("DirectoryId".to_string(), id.clone());
            }
            (id, attributes)
        }
        // "Ref returns the hosted zone ID"; Fn::GetAtt: Id, NameServers. Route 53 ASSIGNS
        // that id — `CreateHostedZone` takes no identifier, and the zone's `Name` is only
        // the DNS name it answers for — so a declaration reports an identifier of Route 53's
        // own shape rather than the name, which no operation of that service would accept as
        // a zone id. `NameServers` is a LIST, so no attribute carries it. This is also the
        // type `super::provisioning` creates in Route 53 itself, which reports the id IT
        // minted back over the `Id` attribute — and THAT id, not this one, is what the stack
        // reports for a zone Route 53 created.
        ROUTE53_HOSTED_ZONE => {
            let id = format!(
                "{HOSTED_ZONE_ID_PREFIX}{}",
                derived_digits(
                    HOSTED_ZONE_ID_SALT,
                    name,
                    HOSTED_ZONE_ID_DIGITS,
                    Alphabet::Upper,
                )
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the health check ID"; Fn::GetAtt: HealthCheckId. Route 53 ASSIGNS
        // that id — `CreateHealthCheck` takes no identifier, and the type declares no name
        // at all — so a declaration reports an identifier of Route 53's own shape (the
        // 8-4-4-4-12 lowercase hex a health check id takes) rather than CloudFormation's
        // `<stack>-<logical id>-<unique id>` name, which no operation of that service would
        // accept as a health check id. This is also the type `super::provisioning` creates
        // in Route 53 itself, which reports the id IT minted back over the `HealthCheckId`
        // attribute — and THAT id, not this one, is what the stack reports for a health
        // check Route 53 created.
        ROUTE53_HEALTH_CHECK => {
            let id = generated_uuid(resource_type, name);
            attributes.insert("HealthCheckId".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the collection ID"; Fn::GetAtt: Arn, Id. Route 53 ASSIGNS that id —
        // `CreateCidrCollection` takes the collection's `Name` and answers the UUID it
        // minted, which is what every call on the collection takes — so a declaration
        // reports an identifier of that service's own shape (the 8-4-4-4-12 lowercase hex
        // the model's `UUID` fixes) rather than the name, and the collection's ARN is built
        // from it the way Route 53 builds one ([`route53_entity_arn`]: no Region and no
        // account, since Route 53 is a global service). This is also the type
        // `super::provisioning` creates in Route 53 itself, which reports the id IT minted
        // and the ARN it built back over these attributes.
        ROUTE53_CIDR_COLLECTION => {
            let id = generated_uuid(resource_type, name);
            attributes.insert(
                "Arn".to_string(),
                route53_entity_arn(ROUTE53_CIDR_COLLECTION_ENTITY, &id),
            );
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the delegation set ARN"; Fn::GetAtt: Id (and `NameServers`, a LIST,
        // which Route 53 assigns and `super::provisioning` reports off its create).
        // `CreateReusableDelegationSet` takes no identifier — the type declares only the
        // caller reference and the zone whose name servers the set is made reusable from —
        // so a declaration reports an identifier of Route 53's own shape rather than
        // CloudFormation's `<stack>-<logical id>-<unique id>` name, which no operation of
        // that service would accept as a `ResourceId`, with the set's ARN built from it the
        // way Route 53 builds one ([`delegation_set_arn`]).
        ROUTE53_DELEGATION_SET => {
            let id = format!(
                "{DELEGATION_SET_ID_PREFIX}{}",
                derived_digits(
                    DELEGATION_SET_ID_SALT,
                    name,
                    HOSTED_ZONE_ID_DIGITS,
                    Alphabet::Upper,
                )
            );
            attributes.insert("Id".to_string(), id.clone());
            (delegation_set_arn(&id), attributes)
        }
        // "Ref returns the traffic policy ARN"; Fn::GetAtt: Id, Type, Version. Route 53
        // ASSIGNS that id — `CreateTrafficPolicy` takes the policy's name and document and
        // answers the id it minted, and the policy's `Name` is only what it is called — so a
        // declaration reports an identifier of that service's own shape (the 8-4-4-4-12
        // lowercase hex a traffic policy id takes, its `TrafficPolicyId` being
        // `@length(min: 1, max: 36)`) rather than the name, which no operation of that
        // service would accept as a policy id. The other two published values are not
        // assigned at all: "for a new traffic policy, the value of `Version` is always 1"
        // (`TrafficPolicy$Version`), and the `Type` is "the DNS type of the resource record
        // sets that Amazon Route 53 creates when you use [the] traffic policy", which the
        // DOCUMENT the declaration carries states ([`declared_record_type`]).
        ROUTE53_TRAFFIC_POLICY => {
            let id = generated_uuid(resource_type, name);
            attributes.insert("Id".to_string(), id.clone());
            if let Some(record_type) = declared_record_type(properties) {
                attributes.insert("Type".to_string(), record_type);
            }
            attributes.insert(
                "Version".to_string(),
                FIRST_TRAFFIC_POLICY_VERSION.to_string(),
            );
            (traffic_policy_arn(&id), attributes)
        }
        // "Ref returns the key ID"; Fn::GetAtt: Arn, KeyId. KMS ASSIGNS that id —
        // `CreateKey` takes no identifier — so a declaration reports an identifier of KMS's
        // own shape (a version-4 UUID) rather than CloudFormation's
        // `<stack>-<logical id>-<unique id>` name, with the key ARN built from it the way
        // KMS builds one (`key/<key id>`). This is also the type `super::provisioning`
        // creates in KMS itself, which reports the id IT minted and the ARN it built back
        // over these attributes — and THOSE, not the ones computed here, are what the stack
        // reports for a key KMS created.
        KMS_KEY => {
            let id = generated_uuid(resource_type, name);
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(KMS_ARN_NAMESPACE, region, &format!("key/{id}")),
            );
            attributes.insert("KeyId".to_string(), id.clone());
            (id, attributes)
        }
        // The eleven AWS AppSync types a GraphQL API's estate, an Event API's and the link of a
        // source API into a Merged API are declared with, whose return
        // values — the ARNs AppSync builds on the ids it mints, and the endpoints only that
        // service can report — are [`appsync`]'s.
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
        | APPSYNC_SOURCE_API_ASSOCIATION => {
            appsync_return_values(resource_type, name, properties, scope, budget)
        }
        // The five AWS Cloud Map types a namespace's estate is declared with, whose return
        // values — the `ns-…`/`srv-…` ids Cloud Map mints, the ARNs it builds on them and the
        // hosted zone only that service can report — are [`service_discovery`]'s.
        SERVICEDISCOVERY_HTTP_NAMESPACE
        | SERVICEDISCOVERY_PUBLIC_DNS_NAMESPACE
        | SERVICEDISCOVERY_PRIVATE_DNS_NAMESPACE
        | SERVICEDISCOVERY_SERVICE
        | SERVICEDISCOVERY_INSTANCE => {
            service_discovery_return_values(resource_type, name, properties, scope, budget)
        }
        // "Ref returns the ARN of the cluster" for both kinds of Amazon MSK cluster, and
        // that ARN is the type's one published `Fn::GetAtt` attribute too. Amazon MSK
        // MINTS it: its resource path is `cluster/<name>/<id>`, where the id is the
        // service's own, so what is computed here is an ARN of that published shape with a
        // stand-in id derived from the resource's name. These are also the types
        // `super::provisioning` creates in Amazon MSK itself, which reports the ARN IT
        // minted back as the resource's identity — and THAT ARN, not this one, is what the
        // stack reports for a cluster MSK created.
        MSK_CLUSTER | MSK_SERVERLESS_CLUSTER => {
            let arn = ::emulator_server::emulator_arn(
                MSK_ARN_NAMESPACE,
                region,
                &format!(
                    "cluster/{name}/{}-{MSK_RESOURCE_ARN_ORDINAL}",
                    generated_uuid(resource_type, name)
                ),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            (arn, attributes)
        }
        // "Ref returns the ARN of the configuration", and `Fn::GetAtt` reads that ARN
        // beside the configuration's LATEST REVISION — its number and the instant it was
        // created. Amazon MSK MINTS all three: the ARN's resource path is
        // `configuration/<name>/<id>-<ordinal>`, where the id and the ordinal are that
        // service's own, and a revision is numbered and timestamped by it — so what is
        // computed here is an ARN of that published shape with a stand-in id derived from
        // the resource's name, the number a created configuration's FIRST revision carries,
        // and a stand-in for the instant only that service can report. This is also the
        // type `super::provisioning` creates in Amazon MSK itself, which reports the ARN and
        // the revision IT minted back as the resource's identity — and THOSE, not the
        // values computed here, are what the stack reports for a configuration MSK created.
        MSK_CONFIGURATION => {
            let arn = ::emulator_server::emulator_arn(
                MSK_ARN_NAMESPACE,
                region,
                &format!(
                    "configuration/{name}/{}-{MSK_RESOURCE_ARN_ORDINAL}",
                    generated_uuid(resource_type, name)
                ),
            );
            attributes.insert("Arn".to_string(), arn.clone());
            attributes.insert(
                MSK_CONFIGURATION_REVISION_CREATION_TIME.to_string(),
                service_assigned_document(name, MSK_CONFIGURATION_REVISION_CREATION_TIME),
            );
            attributes.insert(
                MSK_CONFIGURATION_REVISION_NUMBER.to_string(),
                MSK_CONFIGURATION_FIRST_REVISION.to_string(),
            );
            (arn, attributes)
        }
        // "Ref returns the cluster ARN" for the POLICY attached to one: the resource is the
        // attachment, so its identity is the cluster its declaration names, which the naming
        // rules read out of that declaration ([`super::declared_name_property`]). Its one
        // published attribute is the VERSION the attached policy is at, which only Amazon MSK
        // mints — so what is computed here is a stand-in for a value only that service can
        // report, and `super::provisioning` re-points it at the version `PutClusterPolicy`
        // answered when it attached the document.
        MSK_CLUSTER_POLICY => {
            attributes.insert(
                MSK_CLUSTER_POLICY_CURRENT_VERSION.to_string(),
                service_assigned_document(name, MSK_CLUSTER_POLICY_CURRENT_VERSION),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the Amazon MQ broker ID", and Fn::GetAtt reads the nine values the type
        // publishes ([`MQ_BROKER_ATTRIBUTES`]) — every one of them Amazon MQ's own, which is why
        // the row lives beside this file ([`mq_resources`]) and why
        // [`identity_is_service_assigned`] names this type.
        MQ_BROKER => mq_resources::broker_return_values(region, name, resource_type, attributes),
        // "Ref returns the Amazon MQ configuration ID"; Fn::GetAtt: Arn, Id, Revision.
        // Amazon MQ MINTS the id — `CreateConfiguration` takes a configuration NAME and
        // answers with the `Id` it generated and the `Arn` it built around it
        // (`configuration:<id>`) — and it NUMBERS the revisions, so a declaration reports an
        // identifier of that service's own shape (`c-` and the 128 bits its ids carry), the
        // ARN built from it the way Amazon MQ builds one, and the revision the declared
        // document is stored as ([`MQ_CONFIGURATION_DECLARED_REVISION`]). This is also the
        // type `super::provisioning` creates in Amazon MQ itself, which reports the id, the
        // ARN and the revision IT minted back as the resource's identity — and THOSE, not
        // the ones computed here, are what the stack reports for a configuration Amazon MQ
        // created, which is what [`identity_is_service_assigned`] names this type for.
        MQ_CONFIGURATION => {
            let id = format!(
                "{MQ_CONFIGURATION_ID_PREFIX}{}",
                generated_uuid(resource_type, name)
            );
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    MQ_ARN_NAMESPACE,
                    region,
                    &format!("configuration:{id}"),
                ),
            );
            attributes.insert(
                MQ_CONFIGURATION_REVISION_ATTRIBUTE.to_string(),
                MQ_CONFIGURATION_DECLARED_REVISION.to_string(),
            );
            // The type publishes that id as a `Fn::GetAtt` attribute of its own beside the
            // `Ref`, so it is named here rather than left to the uniform convention: the
            // catalogue's names ARE the schema the registry reports for the type.
            attributes.insert("Id".to_string(), id.clone());
            (id, attributes)
        }
        // "Ref returns the backup vault name"; Fn::GetAtt: BackupVaultArn, BackupVaultName.
        // This is the type `super::provisioning` creates in AWS Backup itself, which then
        // answers with the vault's own ARN — the same ARN this computes, since both are
        // built from the one account id this emulator mints and the vault's name, which is
        // how AWS Backup keys a vault (`backup_vault_arn` in that service's own state
        // module). (A plan and a selection of the same namespace carry no arm here: each
        // one's identifier and ARN are MINTED by AWS Backup, so there is nothing for these
        // naming rules to compute — see [`identity_is_service_assigned`].)
        BACKUP_VAULT => {
            attributes.insert(
                "BackupVaultArn".to_string(),
                ::emulator_server::emulator_arn(
                    BACKUP_ARN_NAMESPACE,
                    region,
                    &format!("backup-vault:{name}"),
                ),
            );
            attributes.insert("BackupVaultName".to_string(), name.to_string());
            (name.to_string(), attributes)
        }
        // The other five AWS Backup rows — the logically air-gapped vault, the audit report
        // plan, the restore testing plan, the tiering configuration and the legal hold —
        // live beside the others ([`backup_estate`]) rather than inline here.
        backup::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT
        | backup::BACKUP_REPORT_PLAN
        | backup::BACKUP_RESTORE_TESTING_PLAN
        | backup::BACKUP_TIERING_CONFIGURATION
        | legal_holds::BACKUP_LEGAL_HOLD => {
            backup_estate::row(resource_type, name, region, attributes)
        }
        // "Ref returns the Amazon Resource Name (ARN) of the private CA"; Fn::GetAtt: Arn,
        // CertificateSigningRequest. Both are Amazon Web Services Private CA's OWN: it
        // mints the ARN (`identity_is_service_assigned` names the type) and it builds the
        // certification request from the key it generated, so neither is a value these
        // naming rules can compute — each is a stand-in
        // ([`super::provisioning::repoint_references`] re-points it at what that service
        // answered once the CA has been created).
        ACMPCA_CERTIFICATE_AUTHORITY => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    ACMPCA_ARN_NAMESPACE,
                    region,
                    &format!("certificate-authority/{name}"),
                ),
            );
            attributes.insert(
                "CertificateSigningRequest".to_string(),
                service_assigned_document(name, "CertificateSigningRequest"),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the ARN of the issued certificate"; Fn::GetAtt: Arn, Certificate.
        // The ARN carries the serial that service allocated and the body is the
        // certificate it signed, so both are stand-ins here too.
        ACMPCA_CERTIFICATE => {
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    ACMPCA_ARN_NAMESPACE,
                    region,
                    &format!("certificate-authority/{name}/certificate/{name}"),
                ),
            );
            attributes.insert(
                "Certificate".to_string(),
                service_assigned_document(name, "Certificate"),
            );
            (name.to_string(), attributes)
        }
        // Fn::GetAtt: CompleteCertificateChain — the certificate the CA was activated with
        // beside the chain above it, which is that service's to assemble. The resource IS
        // the activation of ONE private CA, and `CertificateAuthorityArn` is the property
        // naming it, so that ARN is what identifies the resource.
        ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION => {
            attributes.insert(
                "CompleteCertificateChain".to_string(),
                service_assigned_document(name, "CompleteCertificateChain"),
            );
            let identity = properties
                .get("CertificateAuthorityArn")
                .and_then(|declared| text(declared, scope, 0, budget))
                .unwrap_or_else(|| name.to_string());
            (identity, attributes)
        }
        // The two Hook types a template declares a CloudFormation Hook with. "Ref returns the
        // Hook ARN" and `Fn::GetAtt: HookArn` returns that same ARN — the registry ARN form an
        // activated Hook of this account and Region is addressed by (`type/hook/<Type-Name>`,
        // built by [`crate::state::registry::type_arn`], so the output a stack publishes is
        // the identifier the extension APIs take for a Hook rather than a name of
        // CloudFormation's own).
        //
        // The Hook's own type name is the `Alias` its declaration states ("the type name
        // alias for the Hook … must be in the form `Private::Hook::MyCustomHook`"), which is
        // what makes the ARN name the Hook a client configures rather than the logical id of
        // the resource that declared it; a declaration stating none leaves the ARN on
        // CloudFormation's own generated name for the resource, exactly as every other type
        // whose name is a property does.
        CLOUDFORMATION_GUARD_HOOK | CLOUDFORMATION_LAMBDA_HOOK => {
            let alias = properties
                .get("Alias")
                .and_then(|declared| text(declared, scope, 0, budget))
                .filter(|alias| !alias.is_empty())
                .unwrap_or_else(|| name.to_string());
            let arn = crate::state::registry::type_arn(
                region,
                crate::state::registry::registry_type::HOOK,
                &alias,
            );
            attributes.insert("HookArn".to_string(), arn.clone());
            (arn, attributes)
        }
        // An Amazon Athena CAPACITY RESERVATION is identified by its ARN: that is the
        // resource type's own primary identifier, so "Ref returns" it rather than the
        // reservation's name, and the type publishes the same value as `Arn`. The ARN's form
        // is the one the IAM Service Authorization Reference publishes for the resource type
        // (`arn:<partition>:athena:<region>:<account>:capacity-reservation/<name>`, the
        // resource path Athena's own tagging calls resolve a reservation by —
        // `capacity_reservation_arn` in that service's own state module), so the handle the
        // stack publishes addresses the reservation
        // [`crate::state::provisioning::athena_resources`] created however a client reaches
        // Athena with it. The reservation is still CREATED under the declared name, which is
        // what every Athena call on one takes, and that name is the last segment of this ARN.
        // (The other three `AWS::Athena::*` types are NOT here: a workgroup and a data catalog
        // are each identified by the name they are created under, and a saved query by the
        // `NamedQueryId` Athena minted.)
        crate::state::provisioning::athena_resources::ATHENA_CAPACITY_RESERVATION => {
            let arn =
                crate::state::provisioning::athena_resources::capacity_reservation_arn(region, name);
            attributes.insert("Arn".to_string(), arn.clone());
            (arn, attributes)
        }
        // The two Amazon MemoryDB groups a cluster is configured out of. "Ref returns the
        // name" for each, which is the `ParameterGroupName`/`SubnetGroupName` the declaration
        // states and the identifier every MemoryDB call on one takes, and each publishes its
        // own ARN under the upper-case member name that service's model spells it with
        // ([`UPPER_CASE_ARN_ATTRIBUTE`], `ParameterGroup$ARN` / `SubnetGroup$ARN`).
        //
        // The arm exists for the ARN's RESOURCE PATH: Amazon MemoryDB writes these two
        // segments as one word (`parametergroup/<name>`, `subnetgroup/<name>` — the segments
        // its own `ListTags`/`TagResource` resolve and its describes report in the `ARN`
        // member), where the uniform convention
        // ([`super::super::conventional_attributes`]) would hyphenate the type's segment into
        // `parameter-group`/`subnet-group`. The ARN computed here is therefore the one that
        // service reports for the group of this name, and the conventional `Arn`/`<Type>Arn`
        // names are read off it rather than minted beside it.
        MEMORYDB_PARAMETER_GROUP | MEMORYDB_SUBNET_GROUP => {
            let segment = if resource_type == MEMORYDB_PARAMETER_GROUP {
                MEMORYDB_PARAMETER_GROUP_SEGMENT
            } else {
                MEMORYDB_SUBNET_GROUP_SEGMENT
            };
            attributes.insert(
                UPPER_CASE_ARN_ATTRIBUTE.to_string(),
                ::emulator_server::emulator_arn(
                    MEMORYDB_ARN_NAMESPACE,
                    region,
                    &format!("{segment}/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the name" for each of the three AWS Elemental MediaConvert types, and
        // each publishes `Arn` — "the Amazon Resource Name (ARN) of the queue", of the job
        // template, of the preset. The arm exists for the ARN's RESOURCE PATH: MediaConvert
        // writes it with the PLURAL noun (`queues/<name>`, `jobTemplates/<name>`,
        // `presets/<name>` — the segments its own answers carry in each resource's `Arn`
        // member and its tagging calls resolve), where the uniform convention
        // ([`super::super::conventional_attributes`]) would give them the singular, hyphenated
        // type segment. The ARN computed here is therefore the one that service reports for the
        // resource of this name, which is also the one
        // [`crate::state::provisioning::mediaconvert_resources`] reads off the create's own
        // answer — both built from the one account id this emulator mints and the resource's
        // name.
        MEDIACONVERT_QUEUE | MEDIACONVERT_JOB_TEMPLATE | MEDIACONVERT_PRESET => {
            let segment = match resource_type {
                MEDIACONVERT_QUEUE => MEDIACONVERT_QUEUE_SEGMENT,
                MEDIACONVERT_JOB_TEMPLATE => MEDIACONVERT_JOB_TEMPLATE_SEGMENT,
                _ => MEDIACONVERT_PRESET_SEGMENT,
            };
            attributes.insert(
                "Arn".to_string(),
                ::emulator_server::emulator_arn(
                    MEDIACONVERT_ARN_NAMESPACE,
                    region,
                    &format!("{segment}/{name}"),
                ),
            );
            (name.to_string(), attributes)
        }
        // "Ref returns the record name"; the type publishes no `Fn::GetAtt` attribute. The
        // record name CloudFormation reports is the DNS name WITHOUT its terminal dot: a
        // zone's own names are fully qualified in Route 53 ("Route 53 treats
        // `www.example.com` and `www.example.com.` as identical"), while the value this type
        // hands back is the name in the form a client uses it in — joined into a URL, or
        // compared with the name the template declared minus the dot. The name the record is
        // CREATED under is the declaration's own ([`crate::state::provisioner`]), so the
        // trailing dot is dropped only from the identifier the stack reports.
        ROUTE53_RECORD_SET => (
            without_terminal_dot(name).to_string(),
            attributes,
        ),
        // A ROUTE in a route table. Amazon EC2 mints no identifier for one — every call on a
        // route addresses it by the table it is in and the destination it matches — so the
        // physical resource id of one is that PAIR ([`route_identity`]), which is what the
        // type's `Ref` returns and what its one published attribute carries: "CidrBlock — the
        // CIDR block used for the destination match", the destination the declaration states.
        //
        // Both halves come out of the declaration, so the id carries the stand-in a `Ref` to
        // the route table resolved to until that table is created; the deployment re-points it
        // at the `rtb-…` id Amazon EC2 minted, as it re-points every other value built on one
        // ([`crate::state::provisioning::repoint_identity`]), and a later deployment resolves
        // the declaration against the id in force.
        EC2_ROUTE => {
            let resolved = resolved_members(properties, EC2_ROUTE_IDENTITY_MEMBERS, scope, budget);
            if let Some(destination) = ec2_route_destination(&resolved) {
                attributes.insert("CidrBlock".to_string(), destination);
            }
            let identity = ec2_route_identity(&resolved).unwrap_or_else(|| name.to_string());
            (identity, attributes)
        }
        // The ATTACHMENT that puts one gateway on one VPC. Amazon EC2 mints no identifier for
        // one either — both detaches address it by the gateway and the VPC — so "Ref returns
        // the name of the VPC gateway attachment", which is the KIND of gateway attached and
        // the VPC it is attached to ([`ec2_gateway_attachment_identity`]). The type publishes
        // no `Fn::GetAtt` attribute of its own.
        EC2_VPC_GATEWAY_ATTACHMENT => {
            let resolved =
                resolved_members(properties, EC2_ATTACHMENT_IDENTITY_MEMBERS, scope, budget);
            let identity =
                ec2_gateway_attachment_identity(&resolved).unwrap_or_else(|| name.to_string());
            // "Fn::GetAtt Id" is that same attachment id, so the two cannot disagree: the
            // attribute carries the identity, and the deployment re-points both together once
            // the attach has been made.
            attributes.insert("Id".to_string(), identity.clone());
            (identity, attributes)
        }
        // The two LAKE FORMATION PERMISSION types, each of which declares ONE grant and no
        // name: what identifies a grant is the pair it binds, so that pair is the physical id
        // the type's `Ref` returns ([`crate::state::provisioner::lake_formation_permissions`]
        // holds both projections, beside the arms that make the grant).
        //
        // The newer type's primary identifier is COMPOSITE, and its two halves are the two
        // read-only properties it publishes: `Fn::GetAtt PrincipalIdentifier` is the
        // `DataLakePrincipal` the grant was made to and `Fn::GetAtt ResourceIdentifier` the
        // `Resource` it is on, each as the structure that shape is — so the id is those two
        // joined with the separator a composite identifier is joined with.
        LAKEFORMATION_PRINCIPAL_PERMISSIONS => {
            let declared = resolve(properties, scope, budget).unwrap_or(Value::Null);
            let principal = lake_formation_permissions::principal_identifier(&declared);
            let resource = lake_formation_permissions::resource_identifier(&declared);
            let identity = format!("{principal}{COMPOSITE_IDENTITY_SEPARATOR}{resource}");
            attributes.insert(
                lake_formation_permissions::PRINCIPAL_IDENTIFIER_PROPERTY.to_string(),
                principal,
            );
            attributes.insert(
                lake_formation_permissions::RESOURCE_IDENTIFIER_PROPERTY.to_string(),
                resource,
            );
            (identity, attributes)
        }
        // The legacy type publishes no `Fn::GetAtt` attribute at all, and its id is the
        // principal together with the ARN of the Data Catalog resource the grant is on. A
        // declaration that names neither describes no grant, and such a resource keeps the
        // identifier the naming rules computed.
        LAKEFORMATION_PERMISSIONS => {
            let declared = resolve(properties, scope, budget).unwrap_or(Value::Null);
            let identity = lake_formation_permissions::legacy_identity(&declared, region)
                .unwrap_or_else(|| name.to_string());
            (identity, attributes)
        }
        // Amazon Kinesis Data Streams' delivery CHANNEL and registered CONSUMER, whose rows live
        // beside this file ([`kinesis_streams`]) rather than inline here.
        KINESIS_CHANNEL => kinesis_streams::channel_return_values(region, name, attributes),
        KINESIS_STREAM_CONSUMER => {
            kinesis_streams::consumer_return_values(properties, name, scope, budget, attributes)
        }
        // The account's own Amazon SES Virtual Deliverability Manager configuration: a
        // SINGLETON of the account the call is signed for, identified by the account rather
        // than by any name a declaration states ([`ses_v2_resources`]).
        crate::state::provisioner::ses_v2_resources::SES_VDM_ATTRIBUTES => {
            ses_v2_resources::vdm_attributes_return_values(attributes)
        }
        // The four Amazon Bedrock Agent AUTHORING rows — the prompt, its version, a flow's
        // version and a flow's alias — carried beside each other ([`bedrock_authoring`]).
        BEDROCK_PROMPT | BEDROCK_PROMPT_VERSION | BEDROCK_FLOW_VERSION | BEDROCK_FLOW_ALIAS => {
            bedrock_authoring::row(declared, name, scope, budget, attributes)
        }
        // Amazon DataZone's own control plane: the governance domain and the project,
        // environment profile and project profile a domain holds, whose rows live beside each
        // other ([`datazone`]) rather than inline here.
        other if crate::state::provisioner::datazone_resources::resource_of(other).is_some() => {
            datazone::datazone_return_values(
                other, properties, region, name, scope, budget, attributes,
            )
        }
        // "Ref returns the profiling group name"; its one attribute is the ARN that service
        // identifies the group by ([`codeguru_profiler`]).
        CODEGURUPROFILER_PROFILING_GROUP => codeguru_profiler::row(region, name, attributes),
        // Amazon Transcribe's own control plane: the custom vocabulary, the medical custom
        // vocabulary, the vocabulary filter and the Call Analytics category, whose rows live
        // beside each other ([`transcribe`]) rather than inline here.
        other if crate::state::provisioner::transcribe_resources::resource_of(other).is_some() => {
            transcribe::transcribe_return_values(other, region, name, attributes)
        }
        // AWS IoT's own control plane: the STREAM that delivers a file to a device in chunks,
        // whose row lives beside the table ([`iot_streams`]) rather than inline here.
        crate::state::provisioning::iot_ota_resources::IOT_STREAM => {
            iot_streams::iot_stream_return_values(region, name, attributes)
        }
        // The POLICY on a Multi-Region Access Point: "Ref returns the MrapName".
        s3control::S3_MULTI_REGION_ACCESS_POINT_POLICY => {
            mrap_policy_return_values(properties, name, scope, budget, attributes)
        }
        // Amazon Translate's own control plane: the parallel data resource and the custom
        // terminology, whose rows live beside each other ([`translate`]).
        other if crate::state::provisioner::translate_resources::resource_of(other).is_some() => {
            translate::translate_return_values(other, region, name, attributes)
        }
        // Amazon Comprehend's custom DOCUMENT CLASSIFIER: "Ref returns the document classifier
        // ARN", and `Fn::GetAtt Arn` reads that same ARN — Amazon Comprehend mints neither. The
        // classifier is created under the name its own declaration states, together with the
        // optional `VersionName` that names the version being trained, and every call of that
        // service on one takes the ARN built around both — so the ARN is built here exactly as
        // that service builds one
        // ([`crate::state::provisioner::comprehend_document_classifier::document_classifier_arn`]),
        // and `super::super::super::provisioning` re-reports the identifier the create answered.
        crate::state::provisioner::comprehend_document_classifier::COMPREHEND_DOCUMENT_CLASSIFIER => {
            let version = properties
                .get("VersionName")
                .and_then(|value| text(value, scope, 0, budget));
            let arn = crate::state::provisioner::comprehend_document_classifier::document_classifier_arn(
                region,
                name,
                version.as_deref(),
            );
            attributes.insert(
                crate::state::provisioner::comprehend_document_classifier::CLASSIFIER_ARN_ATTRIBUTE
                    .to_string(),
                arn.clone(),
            );
            (arn, attributes)
        }
        // The IAM Identity Center identity store's own control plane: the GROUP an
        // `AWS::IdentityStore::Group` declares and the MEMBERSHIP an
        // `AWS::IdentityStore::GroupMembership` declares, whose rows live beside each other
        // ([`identity_store`]) rather than inline here.
        IDENTITYSTORE_GROUP | IDENTITYSTORE_GROUP_MEMBERSHIP => {
            identity_store::row(resource_type, properties, name, scope, budget, attributes)
        }
        // Resource Explorer's own control plane: the Region's index, one view of it and the
        // Region's default-view association ([`resource_explorer`]).
        other if crate::state::provisioner::resource_explorer::resource_of(other).is_some() => {
            resource_explorer::resource_explorer_return_values(other, region, name, attributes)
        }
        // AWS License Manager's own control plane: the license configuration, the license and the
        // grant, whose rows live beside each other ([`license_manager`]).
        other if crate::state::provisioner::license_manager::resource_of(other).is_some() => {
            license_manager::license_manager_return_values(other, region, name, attributes)
        }
        // API Portal's own control plane: the product, one page of it, the portal that publishes
        // the products it includes and the sharing policy put on a product ([`apiportal`]).
        other if crate::state::provisioner::apiportal_resources::resource_of(other).is_some() => {
            apiportal::apiportal_return_values(
                other, properties, region, name, scope, budget, attributes,
            )
        }
        _ => (name.to_string(), attributes),
    }
}
