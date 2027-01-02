// SPDX-License-Identifier: CC0-1.0

//! Creating a stack's declared resources in the services that own them, and deleting them
//! when the stack is deleted.
//!
//! ## The rule this module implements
//!
//! A stack is not just a record of a template. When CloudFormation creates a stack it
//! calls the OWNING service's own create API once per resource the template's `Resources`
//! section declares, and it deletes those same resources when the stack is deleted. What
//! each resource IS — the physical id a `Ref` resolves to and the attributes an
//! `Fn::GetAtt` resolves to — is computed by [`super::template`]; what this module adds is
//! the call that makes the resource exist, carrying the tags CloudFormation tags it with
//! ([`StackProvenance`]).
//!
//! The call is made in-process through the handler's own callback into this emulator
//! ([`smithy_server_runtime::OperationContext::callback`]), signed with the emulator's
//! credentials: the resource is created by the SAME code path a client's own
//! `CreateDeliveryStream` or `CreateBucket` goes through, so a stack cannot create a
//! resource that differs from one the service would have created itself.
//!
//! There are TWO shapes that call takes, and which one a type uses follows from what its
//! properties are:
//!
//! * on the owning service's WIRE PROTOCOL, through [`call_json_rpc`] here — for a type
//!   whose properties ARE the create request's own members, like
//!   `AWS::KinesisFirehose::DeliveryStream`, where the evaluated property DOCUMENT is
//!   passed through verbatim with only the name CloudFormation decides set on the way out.
//!   A typed SDK builder cannot carry a document through: it would need every member of
//!   every destination configuration mapped by hand, which is precisely the mapping that
//!   would drift from the model as the service grows;
//! * through the owning service's official AWS SDK client over this same in-process
//!   callback — for a type whose properties are NOT the create's members and whose service
//!   speaks a protocol other than awsJson (`AWS::S3::Bucket` on restXml through
//!   `aws-sdk-s3`, `AWS::IAM::Role` on awsQuery through `aws-sdk-iam`), where the members
//!   the create takes are named one by one anyway, so the typed builder costs nothing and
//!   the protocol's serialization is the SDK's rather than this crate's.
//!
//! Both shapes ride the one signed, in-process transport below ([`dispatch`]), so neither
//! reaches the network and both are served by the router that serves a client's own call.
//!
//! ## What this module owns, and what [`super::provisioner`] owns
//!
//! This module is the part that is the SAME for every resource type: reconciling what a
//! deployment declares against what the stack already has ([`reconcile`]), deleting what
//! it replaced or what the stack's own deletion owes ([`delete`]), and the in-process,
//! signed transport each of those calls rides on ([`call_json_rpc`] for a service whose
//! model declares awsJson, [`call_query`] for one that declares awsQuery — the wire is the
//! called service's, not this one's). The part that is
//! per type — which service owns it, and the create, update and delete calls that make its
//! resources exist, change and stop existing — is [`super::provisioner`]'s catalogue for
//! every type it already carries, and a module of its own for a type added since that file
//! passed the length a change to this repository may touch ([`lambda_function`],
//! [`lambda_permission`]). Either way the algorithm reaches it only through [`owner_for`],
//! so adding a resource type never touches the algorithm here.
//!
//! A type whose properties are not the create's own members is mapped the one way its
//! owning API takes them, and no further: an `AWS::SQS::Queue`'s properties are the
//! queue's ATTRIBUTES, named identically on both sides, so they are passed through as the
//! `CreateQueue` `Attributes` map ([`queue_attributes`]) rather than as request members.
//! Either way the mapping is the documented correspondence between the type's property
//! names and the API's, never a per-member translation table.
//!
//! ## What a resource type needs before a stack can create it
//!
//! [`owner_for`] maps a template resource type
//! to the operations of the service that owns it. The type usually names that service
//! itself: its middle segment is the service model's own `awsService.cloudFormationName`
//! (Amazon Data Firehose's model carries `cloudFormationName: KinesisFirehose`, so its
//! streams are `AWS::KinesisFirehose::DeliveryStream`). Where CloudFormation's own
//! resource reference publishes a different name the published one wins — Amazon ECR
//! Public's model carries `cloudFormationName: ECRPUBLIC`, but its repositories are
//! published as `AWS::ECR::PublicRepository`, beside the private registry's
//! `AWS::ECR::Repository` — because the type is what a template spells, not what a model
//! suggests.
//!
//! What a type's PROPERTIES are decides how its create call is built, which is why that
//! half lives per type in [`super::provisioner`]: for
//! `AWS::KinesisFirehose::DeliveryStream` the properties ARE the request's members, so the
//! evaluated document is passed through verbatim; for `AWS::ECR::PublicRepository` and the
//! `AWS::OpenSearchServerless::*` types they are not (`RepositoryName` /
//! `RepositoryCatalogData.RepositoryDescription` against `repositoryName` /
//! `catalogData.description`, and `Name`/`Type`/`Policy` against `name`/`type`/`policy`), so
//! those arms map the members the resource reference publishes one by one, and send nothing
//! for a property the template leaves out; and for `AWS::ECS::Cluster` they are the same
//! members in a different CASE, with one renamed, so that arm re-cases them.
//!
//! A type with no entry there is left DECLARED-ONLY: [`StoredResource::materialised`]
//! stays `false` and nothing is created in any service. Such a resource still carries the
//! physical id and the attributes CloudFormation DOCUMENTS for its type, because those are
//! computed from the template and the stack's own identity; that is what lets a stack's
//! `Outputs` name a resource of a type no service here creates yet. The per-resource reads
//! (`DescribeStackResources` and its siblings) report it as the stack DECLARED it, with
//! the status of the deployment that recorded it — this emulator's inherited scope for
//! such a type, not a claim that the resource exists in that service. Adding a provisioner
//! for another type is a local change: one arm in [`owner_for`] and the create/delete pair
//! it names, and that type's resources then really are created and deleted.
//!
//! ## Whose the resource's IDENTITY is
//!
//! For most types CloudFormation decides it: "Ref returns the bucket name", the queue url
//! it built, the stream name the template asked for — [`super::template`] computes the
//! physical resource id from the template and the stack, and the create call carries it
//! OUT to the owning service as the name of the resource to make.
//!
//! For a type whose owning service ASSIGNS the resource's identity it is the other way
//! round ([`super::template::identity_is_service_assigned`]): FIS mints an experiment
//! template's id, AWS WAF Classic answers `CreateIPSet` with an `IPSetId` of its own and
//! "Ref returns the IPSet ID", and Amazon EMR answers `RunJobFlow` with the `j-` job-flow id
//! an `AWS::EMR::Cluster`'s `Ref` returns — so the id a stack's `Ref`, its `Outputs` and its
//! per-resource reads report is the one that service answered, and the name CloudFormation
//! computed is only what the create asked for. [`reconcile`] adopts that id ([`Created`])
//! and the `Id`/`<Type>Id` attributes are re-pointed at it
//! ([`adopt_minted_identity`]), while a later deployment of the same resource keeps it
//! rather than recomputing one ([`super::StoredStack::deploy_template`]): the stack's own
//! deletion has to address the resource by the id its service knows it by.
//!
//! A type that DOES have an entry is never passed off as created: whatever its owning
//! service answers short of success — a modelled refusal, the 501 of an operation this
//! emulator has not implemented, or an answer that identifies nothing at all — leaves the
//! stack `CREATE_FAILED` with that answer as the reason, because the one thing an
//! attempted create that did not answer 2xx tells you is that the resource was not
//! created. A declaration that is missing a property its resource type REQUIRES is
//! refused the same way, naming that property.
//!
//! ## An identifier the owning service assigns
//!
//! Most types' physical resource id is a name the template asked for, which is why
//! [`super::template::provision`] can compute it. Some are SERVER-minted instead: an
//! OpenSearch Serverless collection's `Ref` is its `CollectionId`, which only the create
//! reports. Such a type's create answers that identifier ([`Created`]) and it replaces the
//! computed one, and
//! [`identity_is_service_assigned`](super::template::identity_is_service_assigned) is what
//! tells a re-deploy to carry the recorded identifier forward rather than read the
//! resource as replaced.
//!
//! A resource of ANOTHER such resource — a Resolver rule routing through a Resolver
//! endpoint of the same template — names it by a reference the declaration resolved before
//! either existed, so that property holds the stand-in the naming rules computed. Once the
//! endpoint's create has answered, a property of a resource this walk has not reached yet
//! whose value IS that stand-in is re-pointed at the minted identifier
//! ([`repoint_references`]): the create carries the identifier the owning service knows its
//! dependency by. A declaration that composes such an identifier INTO ITS OWN NAME — a log
//! group named `/aws/<service>/<kind>/<the api id of an api in the same template>` — is the
//! same case one level in: the identity the naming rules took from that name carries the
//! stand-in too, so it is re-pointed with the declaration ([`repoint_identity`]) and the
//! resource is created under the name every reader of that dependency builds. Only the
//! declarations that READ the minted resource are re-pointed with its pair where the stand-in
//! is the NAME the declaration asked for ([`pairs_for`]), since that is a value any other
//! declaration may state as its own. A LATER
//! deployment resolves its declarations against the identifiers the
//! stack already has ([`super::StoredStack::deploy_template`]), which is what makes a
//! re-deploy of the same template read as unchanged.
//!
//! ## Identity, and the isolation these calls can and cannot carry
//!
//! The call is signed with the EMULATOR's own credentials, because that is what they are
//! for: "The emulator's own (root) credentials, `ctx.callback().credentials()` and
//! `ctx.callback().aws_credentials_provider()`, only sign this operation's in-process
//! calls to other services" (`AGENTS.md`). The caller's own signature cannot be reused —
//! the emulator never holds a client's secret (its `CredentialStore` holds only
//! credentials an operation minted), so no signature of the caller's could be produced
//! here.
//!
//! What the call is signed with is not what DECIDES it, though. A stack operation acts as
//! the stack's service role — "CloudFormation uses the role's credentials to make calls on
//! your behalf" — so the permissions that role carries are what say whether the change this
//! call asks for may be made at all, and a call that role is denied is never sent
//! ([`super::service_role`], asked in [`call_json_rpc`] and [`call_query`] before either
//! writes a request).
//!
//! Nor is there state for a credential to select. Every service of this emulator reaches
//! its store by TYPE out of the ONE `InMemoryEngine` the router builds and hands to all of
//! them (`AGENTS.md`: "`engine` is deliberately ONE crate shared by every service crate
//! and the router"; `::engine::InMemoryEngine::state::<T>()` takes no identity), and every
//! ARN it mints carries the single canonical account id
//! (`::emulator_server::EMULATOR_ACCOUNT_ID`). A stack's stream therefore lands in exactly
//! the store a client's own `CreateDeliveryStream` writes to — which is the point of
//! provisioning it — and the account half of a credential scope has one value, so the
//! REGION is the only part there is to propagate: these calls carry the stack's own
//! Region, the one the call that created it was signed for, on both the create and the
//! delete.
//!
//! What this module does keep apart is one STACK's resources from another's: a stack's
//! deletion deletes the resources ITS OWN records say it created
//! ([`StoredResource::materialised`]), never everything an owning service happens to hold.
//! Whether a resource another stack (or a client) already created can be deployed over is
//! the OWNING service's answer, not this module's: Firehose refuses the create with its own
//! uniqueness rule ("This name must be unique per Amazon Web Services account in the same
//! Amazon Web Services Region"), which leaves the second stack `CREATE_FAILED` with that
//! refusal and the existing stream untouched, while S3 answers a re-create of a bucket the
//! caller already owns with 200 in us-east-1 ("for legacy compatibility, if you re-create
//! an existing bucket that you already own…"), so that create is accepted and the bucket
//! is left exactly as it was — nothing is re-created and nothing in it is cleared. The
//! stack's own deletion then deletes what ITS records say it created, so a bucket it
//! deployed over is deleted by the stack that recorded it, and one that still holds objects
//! is refused by S3 and reported as `DELETE_FAILED`. Both answers are held to by
//! `core/router/tests/all/cloudformation_provisions_stack_resources.rs` and by
//! `tests/all/stack_resource_provisioning.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use serde_json::Value;

use super::provisioner::{provisioner_for, Provisioner};
use super::StoredResource;

/// The `AWS::ApiGateway::*` types of the REST control plane: created in Amazon API Gateway
/// itself ([`apigateway_rest_api`]). Visible to the rest of this service's state because two
/// of those types' own NAMES live here, beside the arms that provision them (the replacement
/// rules read the properties each record cannot take anew, which are the labels that
/// service's own calls address one by).
pub(in crate::state) mod apigateway_rest_api;
/// The five `AWS::Athena::*` types a stack declares — the workgroup its queries run in, the
/// data catalog they are routed through, the query it saves in that workgroup, the statement it
/// prepares for that workgroup's queries and the capacity
/// its queries run on: created in
/// Amazon Athena itself ([`athena_resources`]). Visible to the rest of this service's state
/// because the saved query's own type NAME lives here, beside the arm that provisions it (the
/// identity in force is the id that create answers, and the properties such a query cannot take
/// anew are read off the type).
pub(in crate::state) mod athena_resources;
/// The two AppSync custom-domain types a stack declares — the domain itself and the mapping
/// of an API onto it: visible to the rest of this service's state because the types' own
/// NAMES live here, beside the arms that provision them (the naming rules read the property
/// each takes its identifier from, and the replacement rules the one that is fixed when the
/// domain is made).
pub(in crate::state) mod appsync_domain_names;
/// The seven `AWS::AppConfig::*` types a stack declares — the application, its environment,
/// the configuration profile that reads a configuration, the deployment strategy that
/// rolls one out, the experiment declared over them, the extension that acts at AppConfig's
/// action points and the association that binds one to a resource: created in AWS AppConfig
/// itself ([`appconfig_resources`]).
mod appconfig_resources;
/// The tag set an `AWS::AppConfig::*` resource that already exists is to end up carrying,
/// reconciled onto the live resource through that service's own `TagResource`/`UntagResource`
/// — AppConfig's own surface for the reconciliation [`rest_tag_reconciliation`] makes, asked
/// for every taggable AppConfig type, since no AppConfig call that CHANGES one of them carries
/// a tag ([`appconfig_tags`]).
mod appconfig_tags;
/// The two `AWS::AppConfig::*` types a ROLLOUT is declared with — the configuration content
/// hosted for a profile, and the deployment of one version of it into an environment: created in
/// AWS AppConfig itself ([`appconfig_rollout`]).
mod appconfig_rollout;
/// `AWS::AppConfig::ExperimentRun`: one RUN of an experiment definition of that estate, started
/// in AWS AppConfig itself ([`appconfig_experiment_run`]).
mod appconfig_experiment_run;
/// The three `AWS::AppSync::*` types a stack declares beyond a GraphQL API's own estate — an
/// Event API, the channel namespaces events travel over on it, and the link of a source API
/// into a Merged API: created in AWS AppSync itself ([`appsync_event_and_merged_apis`]).
mod appsync_event_and_merged_apis;
/// The six `AWS::AppSync::*` types a GraphQL API's estate is declared with — the API, its
/// schema, its data sources, its resolvers, its pipeline functions and its API keys: created
/// in AWS AppSync itself ([`appsync_resources`]).
pub(super) mod appsync_resources;
/// The tag set an `AWS::AppSync::*` resource that already exists is to end up carrying,
/// reconciled onto the live resource through that service's own `TagResource`/`UntagResource`
/// — AppSync's own surface for the reconciliation [`rest_tag_reconciliation`] makes, asked for
/// every taggable type of those two modules, since no AppSync call that CHANGES one of them
/// carries a tag ([`appsync_tags`]).
mod appsync_tags;
/// Reconciling the tag set CloudFormation is the source of onto a resource that ALREADY EXISTS,
/// through the `TagResource`/`UntagResource`/`ListTagsForResource` trio a REST-JSON service
/// publishes for it — the ONE reading of that reconciliation, which each service's own module
/// states its surface for ([`rest_tag_reconciliation`]).
mod rest_tag_reconciliation;
/// The documents an `AWS::AppSync::*` declaration holds in Amazon S3 rather than in the
/// template — a resolver's or a function's code, a schema's definition, a mapping template, a
/// channel namespace's handlers — read from the object the declaration addresses and submitted
/// as the property whose text they are ([`appsync_s3_documents`]).
mod appsync_s3_documents;
/// Reading the Amazon S3 OBJECT a declaration addresses as the text of the property whose
/// document it is — the one reading a resource PROVIDER of this crate makes of a staged object
/// ([`staged_object`]); a read made AS THE CALLER is [`crate::state::template_url`]'s.
mod staged_object;
/// The OpenAPI definition an api declaration holds in Amazon S3 rather than in the template,
/// read from the object the declaration addresses and imported as the document it is
/// ([`apigateway_definitions`]). Visible to the rest of this service's state because BOTH api
/// types publish that reference and one of the two arms that reads it lives in
/// [`crate::state::provisioner`].
pub(in crate::state) mod apigateway_definitions;
/// Reading a declared property document as the TYPES the owning API models its members as —
/// the one walk every provisioning arm whose owning model types a member as a number or a
/// boolean reaches ([`modelled_declaration`]).
mod modelled_declaration;
// Re-exported to the rest of `crate::state` because the per-type arms of
// [`crate::state::provisioner`] are in the same position as the ones here: the owning model of
// the call THEY make types members as numbers and booleans too, so they read a declaration
// through this one walk rather than a second copy of it.
pub(in crate::state) use modelled_declaration::{modelled_declaration, ModelledScalar};
/// What Amazon ECS models the members of its create calls as, where that is not text — the
/// member catalogue the three `AWS::ECS::*` arms read a declaration through
/// ([`ecs_scalars`]). Visible to the rest of this service's state because two of those arms
/// live in [`crate::state::provisioner`].
pub(in crate::state) mod ecs_scalars;
/// The three Amazon SageMaker AI Studio types a stack declares — the domain, a user profile of
/// one and a shared space in one: created in that control plane itself ([`sagemaker_studio`]).
/// Visible to the rest of this service's state because the types' own NAMES live here, beside
/// the arms that provision them (the return-value rules name all three, the model validation the
/// properties each one requires).
pub(in crate::state) mod sagemaker_studio;
/// The Amazon SageMaker AI entities a stack declares beside that Studio estate — an experiment
/// and a trial component, the three lineage entities, an algorithm, a model package, a hub, a
/// model card, an app image configuration, a Studio lifecycle configuration, a code repository,
/// a feature group and an AI workload configuration: created in that control plane itself
/// ([`sagemaker_ai_entities`]). Visible to the rest of this service's state because the types'
/// own NAMES live here, beside the arms that provision them (the registry of recognised types
/// carries each one, the naming rules bound a generated name, and the return-value rules name
/// the two whose identity that service assigns).
pub(in crate::state) mod sagemaker_ai_entities;
/// The custom SageMaker AI IMAGE a stack declares, created in that same control plane
/// ([`sagemaker_image`]). Visible to the rest of this service's state for the reason the Studio
/// types above are: the type's own name and the ARN its identity is built from live here, beside
/// the arms that provision it.
pub(in crate::state) mod sagemaker_image;
/// The five `AWS::ServiceDiscovery::*` types a Cloud Map namespace's estate is declared with —
/// an HTTP, a public DNS and a private DNS namespace, a service of one, and an instance
/// registered in a service: created in AWS Cloud Map itself ([`service_discovery`]).
mod service_discovery;
/// The two `AWS::ApplicationAutoScaling::*` types a stack declares — the scalable target and
/// the policy that steers it: visible to the rest of this service's state because the types'
/// own NAMES live here, beside the arms that provision them
/// ([`super::template::return_values`] names the two whose identity their create answers).
pub(super) mod application_auto_scaling;
/// Where `AWS::AutoScaling::ScalingPolicy` is provisioned — the catalogue's own arm
/// ([`crate::state::provisioner::auto_scaling_policies`]) — beside the guard that keeps the
/// type to ONE owner, so no module reached earlier by [`owner_for`] can shadow it
/// ([`autoscaling_scaling_policy`]).
mod autoscaling_scaling_policy;
/// The two CloudFront types a stack declares — the distribution and the origin access
/// control its origins reach a private bucket with: created in Amazon CloudFront itself
/// ([`cloudfront_resources`]).
mod cloudfront_resources;
/// The two types a stack deploys CODE SIGNING with — the AWS Signer signing profile and the AWS
/// Lambda code signing configuration that trusts its versions: created in the services that own
/// them ([`code_signing`]). Visible to the rest of this service's state because each type's own
/// schema facts live here beside the arm that provisions it — the values AWS assigns, the ones a
/// resource cannot take a new value for, and the publisher list whose items the provider's model
/// validation holds to the ARN spelling.
pub(in crate::state) mod code_signing;
mod cognito_identity_pool;
/// The three Amazon Cognito user-pool types a stack declares — the user pool, the app client
/// that signs in against it and the identity provider it federates with: visible to the rest
/// of this service's state because the types' own NAMES live here, beside the arms that
/// provision them ([`super::template::return_values`] names the two whose identity their
/// create answers, and the one whose name property it reads).
pub(in crate::state) mod cognito_user_pool;
/// `AWS::DynamoDB::Table`: visible to the rest of this service's state because the type's
/// own NAME lives here, beside the arm that provisions it, and more than one module answers
/// about that type ([`super::resource_inventory`]).
pub(super) mod dynamodb_table;
/// `AWS::EC2::FlowLog`: the VPC flow log a stack declares, turned on in Amazon EC2 itself
/// ([`ec2_flow_log`]). Visible to the rest of this service's state because the type's own NAME
/// lives here, beside the arms that provision it (the return-value rules name the type, whose
/// identity its create answers).
pub(in crate::state) mod ec2_flow_log;
/// `AWS::EC2::Instance`: the instance a stack declares, launched in Amazon EC2 itself
/// ([`ec2_instance`]).
mod ec2_instance;
/// The three Amazon VPC IPAM types a stack declares — the IPAM, a scope of one and a pool in
/// a scope: created in Amazon EC2 itself ([`ec2_ipam`]). Visible to the rest of this service's
/// state because the types' own NAMES live here, beside the arms that provision them (the
/// resource-type registry names all three).
pub(in crate::state) mod ec2_ipam;
/// The Amazon EC2 TRANSIT GATEWAY types a stack declares — the gateway, an additional route
/// table of one and the attachment that joins a VPC to one: created in Amazon EC2 itself
/// ([`ec2_transit_gateway`]). Visible to the rest of this service's state because the types'
/// own NAMES and the names of the attributes each publishes live here, beside the arms that
/// provision them (the return-value rules name all four, whose identity their creates answer).
pub(in crate::state) mod ec2_transit_gateway;
/// The two Amazon EC2 transit gateway ROUTING BINDINGS a stack declares — the association
/// that binds an attachment to a route table and the propagation that pushes its routes into
/// one: made in Amazon EC2 itself ([`ec2_transit_gateway_routing`]). Visible to the rest of
/// this service's state because the types' own NAMES and the pair that identifies one live
/// here, beside the arms that provision them (the identity rules name both types' composite
/// primary identifier).
pub(in crate::state) mod ec2_transit_gateway_routing;
/// The Amazon EC2 transit gateway STATIC ROUTE a stack declares — the entry that sends one
/// destination prefix of one route table to an attachment, or drops it: created in Amazon EC2
/// itself ([`ec2_transit_gateway_route`]). Visible to the rest of this service's state because
/// the type's own NAME and the pair that identifies one live here, beside the arms that
/// provision it (the identity rules name the type's composite primary identifier).
pub(in crate::state) mod ec2_transit_gateway_route;
/// The Amazon EC2 network PLUMBING types a stack declares — the DHCP options set and the
/// association that puts one on a VPC, the network ACL, an entry of it and the association that
/// puts one on a subnet, the customer gateway and the customer-managed prefix list: created in
/// Amazon EC2 itself ([`ec2_network_plumbing`]). Visible to the rest of this service's state
/// because the types' own NAMES live here, beside the arms that provision them (the
/// return-value rules name the ones whose identity their creates answer).
pub(in crate::state) mod ec2_network_plumbing;
/// The `Fn::GetAtt` attributes the Amazon EC2 VPC, subnet and network-interface types publish
/// that only that service can decide, read off what it reported for the resource
/// ([`ec2_published_attributes`]). Visible to the rest of this service's state because the
/// creates that publish them sit in two different trees: the network interface's is
/// [`ec2_vpc_network`]'s and the VPC's and the subnet's are [`super::provisioner`]'s own.
pub(in crate::state) mod ec2_published_attributes;
/// `AWS::EC2::VPNConnection`: the Site-to-Site VPN connection a stack declares, created in
/// Amazon EC2 itself ([`ec2_vpn_connection`]). Visible to the rest of this service's state
/// because the type's own NAME and the name of the attribute it publishes live here, beside the
/// arms that provision it (the return-value rules name the type, whose identity its create
/// answers).
pub(in crate::state) mod ec2_vpn_connection;
/// `AWS::EC2::SpotFleet`: the Spot Fleet request a stack declares, made in Amazon EC2 itself
/// ([`ec2_spot_fleet`]).
mod ec2_spot_fleet;
/// The three `AWS::EFS::*` types an Amazon EFS estate is declared with — the file system, an
/// access point of one and the mount target a VPC reaches it through: created in Amazon EFS
/// itself ([`efs_resources`]). Visible to the rest of this service's state because the types'
/// own NAMES live here, beside the arms that provision them (the return-value rules name all
/// three, whose identity their creates answer, and the replacement rules the properties one
/// cannot take anew).
pub(in crate::state) mod efs_resources;
/// The four `AWS::S3Files::*` types an S3 Files estate is declared with — the file system, an
/// access point of one, the resource policy on one and the mount target a VPC reaches it
/// through: created in the S3 Files control plane itself ([`s3files_resources`]). Visible to
/// the rest of this service's state for the same reason [`efs_resources`] is: the types' own
/// NAMES and the names of the attributes each publishes live here, beside the arms that
/// provision them.
pub(in crate::state) mod s3files_resources;
/// The two `AWS::IdentityStore::*` types a stack declares — the IAM Identity Center
/// identity-store group and the membership that puts a member in one: created in the identity
/// store itself ([`identitystore_resources`]). Visible to the rest of this service's state for
/// the reason [`s3files_resources`] is: the types' own NAMES and the name of the attribute each
/// publishes live here, beside the arms that provision them.
pub(in crate::state) mod identitystore_resources;
/// The `AWS::S3::AccessPoint` arms: the access point Amazon S3 Control makes on a bucket.
pub(in crate::state) mod s3_access_point;
/// The WIRE both Amazon S3 Control provisioners write on — that service's signing name, its path
/// space, the account header and the XML namespace — and the declared values they read, in one
/// place so the two cannot drift.
mod s3control_wire;
/// The other Amazon S3 Control types a stack declares — the Multi-Region Access Point and the
/// policy on one, the Storage Lens group and the three S3 Access Grants types — beside the
/// names of the attributes each of them publishes: visible to the rest of this service's state
/// for the reason [`s3files_resources`] is, since the return-value catalogue reads those names
/// from here.
pub(in crate::state) mod s3control_resources;
/// The Amazon EC2 VPC-network types a stack declares, created in Amazon EC2 itself, beside
/// the readers of that service's own answers that their arms are built from: visible to the
/// rest of this service's state because the reading of a describe's RESULT SET
/// ([`ec2_vpc_network::set_entry`]) is what resolves an AWS-specifically typed parameter's
/// value too ([`super::parameter_constraints::aws_specific_types`]).
pub(super) mod ec2_vpc_network;
/// `AWS::ECR::PullThroughCacheRule`: the pull through cache rule a stack wires, registered in
/// the private Amazon ECR registry itself. Visible to the rest of this service's state because
/// the type's own NAME lives here, beside the arm that provisions it
/// ([`ecr_pull_through_cache_rule`]).
pub(in crate::state) mod ecr_pull_through_cache_rule;
/// `AWS::ECS::TaskDefinition`: the revision a stack declares, registered in Amazon ECS
/// itself ([`ecs_task_definition`]).
mod ecs_task_definition;
/// The five `AWS::ElasticLoadBalancingV2::*` types a stack declares — the load balancer, the
/// target group traffic is routed to, the listener on the load balancer, the rule that
/// routes a request and the trust store client certificates are authenticated against:
/// created in Elastic Load Balancing itself
/// ([`elastic_load_balancing`]).
pub(super) mod elastic_load_balancing;
/// `AWS::ElasticLoadBalancingV2::ListenerCertificate`: the certificates a stack adds to the
/// certificate list of a listener, added in Elastic Load Balancing itself
/// ([`elbv2_listener_certificate`]).
mod elbv2_listener_certificate;
/// `AWS::ElasticLoadBalancingV2::TrustStoreRevocation`: the revocation file a stack adds to a
/// trust store, added in Elastic Load Balancing itself. Visible to the rest of this service's
/// state because the type's own NAME, the identity it publishes and the properties a revocation
/// file cannot take a new value for live here, beside the arm that provisions it
/// ([`elbv2_trust_store_revocation`]).
pub(in crate::state) mod elbv2_trust_store_revocation;
mod iam_policy;
/// `AWS::IoT::Authorizer`: the custom authorizer a stack declares, created in AWS IoT
/// itself ([`iot_authorizer`]).
pub(super) mod iot_authorizer;
/// `AWS::IoT::Stream` and `AWS::IoT::OTAUpdate`: the stream a stack declares for delivering a
/// file to devices in chunks and the over-the-air update it deploys from one, each created in
/// AWS IoT itself. Visible to the rest of this service's state because the types' own names,
/// the property each names its resource with and the properties an update takes no new value
/// for live here, beside the arms that provision them ([`iot_ota_resources`]).
pub(in crate::state) mod iot_ota_resources;
/// `AWS::IoT::ProvisioningTemplate` and `AWS::IoT::RoleAlias`: the fleet-provisioning
/// template a stack declares and the role alias a device assumes credentials through, each
/// created in AWS IoT itself ([`iot_provisioning_resources`]).
pub(super) mod iot_provisioning_resources;
/// `AWS::IoT::Thing`: the thing a stack declares, registered in AWS IoT's own thing
/// registry ([`iot_thing`]).
pub(super) mod iot_thing;
/// `AWS::IoT::TopicRule`: the topic rule a stack declares, created in AWS IoT itself
/// ([`iot_topic_rule`]).
pub(super) mod iot_topic_rule;
mod lambda_alias;
/// The CodeDeploy DEPLOYMENT that carries out a Lambda alias's traffic shift, for an alias
/// whose declaration hands the shift to CodeDeploy with a `CodeDeployLambdaAliasUpdate`
/// `UpdatePolicy` ([`codedeploy_alias_deployment`]).
mod codedeploy_alias_deployment;
mod lambda_event_invoke_config;
/// `AWS::Lambda::EventSourceMapping`: the mapping a stack declares, created in AWS Lambda
/// itself. Visible to the rest of this service's state because the type's NAME and the
/// properties a mapping cannot take a new value for live here, beside the arm that
/// provisions it ([`lambda_event_source_mapping`]).
pub(super) mod lambda_event_source_mapping;
/// `AWS::Lambda::Function`: the function a stack declares, created in AWS Lambda itself.
/// Visible to the rest of this service's state because the names of the composite
/// `SnapStartResponse` return value's members live here ([`lambda_function`]).
pub(in crate::state) mod lambda_function;
/// `AWS::Lambda::LayerVersion`: the layer version a stack declares, published in AWS Lambda
/// itself. Visible for the reason [`lambda_event_source_mapping`] is
/// ([`lambda_layer_version`]).
pub(super) mod lambda_layer_version;
mod lambda_permission;
/// The two `AWS::Lambda::*` types whose resource is a POLICY DOCUMENT AWS Lambda holds about
/// another resource — one statement of a layer version's policy, and the whole resource-based
/// policy of the resource a declaration names. Visible to the rest of this service's state
/// because the types' own names and the properties neither takes a new value for live here,
/// beside the arms that provision them ([`lambda_resource_grants`]).
pub(in crate::state) mod lambda_resource_grants;
/// The member catalogue every `AWS::Lambda::*` arm reads its declaration through, so a
/// quoted number or boolean reaches AWS Lambda as the type that service models it as
/// ([`lambda_scalars`]).
mod lambda_scalars;
use lambda_scalars::lambda_declaration;
/// `AWS::Lambda::Url`: the function URL a stack declares, created in AWS Lambda itself.
/// Visible for the reason [`lambda_event_source_mapping`] is ([`lambda_url`]).
pub(in crate::state) mod lambda_url;
/// `AWS::Lambda::Version`: the function version a stack declares, published in AWS Lambda
/// itself. Visible for the reason [`lambda_event_source_mapping`] is ([`lambda_version`]).
pub(super) mod lambda_version;
/// The resources of ONE level of a stack's dependency relation, asked about together, so a
/// stack operation costs about one coming-up window per LEVEL rather than one per resource
/// ([`level_readiness`]).
mod level_readiness;
/// The Amazon CloudWatch Logs types a stack declares — a log group, a stream inside one and
/// a metric filter on one: visible to the rest of this service's state because the types'
/// own NAMES live here, beside the arms that provision them, and more than one module answers
/// about them ([`super::template`] reads a metric filter's own name property).
pub(super) mod logs_resources;
/// The three `AWS::MediaConvert::*` types a transcoding estate is declared with — the queue
/// jobs run in, the job template they are created from and the preset an output is written
/// with: created in AWS Elemental MediaConvert itself ([`mediaconvert_resources`]).
mod mediaconvert_resources;
/// The ten `AWS::MediaConnect::*` types a live-contribution estate is declared with — the FLOW
/// and the source, output, media stream and VPC interface of one, the GATEWAY of a hybrid
/// deployment, and the router network interface, input, output and source endpoint of the router
/// estate: created in AWS Elemental MediaConnect itself ([`mediaconnect_resources`]). Visible to
/// the rest of this service's state because the types' own NAMES live here, beside the arms that
/// provision them, and more than one module answers about them.
pub(in crate::state) mod mediaconnect_resources;
/// The eleven `AWS::MediaLive::*` types a live-video estate is declared with — the two monitoring
/// template families and the signal map over them, the MediaLive Anywhere network, cluster and
/// channel placement group, the SDI source, and the INPUT and CHANNEL a live-video workflow is
/// made of: created in AWS Elemental MediaLive itself ([`medialive_resources`]).
pub(in crate::state) mod medialive_resources;
/// `AWS::CloudFormation::Stack`: the NESTED STACK a stack declares, created in
/// CloudFormation itself ([`nested_stack`]).
mod nested_stack;

/// Whether the request being served is the deployment of a NESTED stack — one this service's
/// own provisioning made while deploying the stack that declares it, as against a call a
/// client made on a stack itself ([`nested_stack::deploying_a_nested_stack`]).
///
/// A stack operation reads it to tell the two apart: the deployment of a stack reconciles
/// every child stack it declares, so what that deployment asks of a child is carried out even
/// where it restates the configuration the child already carries — which is how a child
/// reports the deployment it took part in. A client's own call carries nothing of the kind.
///
/// All a request carrying it can ask for is the deployment of the template the stack already
/// has, which a client can ask for anyway by submitting a revision of it: the work it sets off
/// is held to exactly the bounds every other deployment is, and the nesting a chain may reach
/// through is bounded by the chain itself ([`nested_stack`]), which a longer value only makes
/// shorter.
pub(crate) fn deploying_a_nested_stack(
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> bool {
    nested_stack::deploying_a_nested_stack(ctx)
}

/// Whether the request being served is a read THIS service made while provisioning, and which
/// stack it is about — what keeps one client call to one pass per stack ([`progress_probe`]).
mod progress_probe;
/// `AWS::RUM::AppMonitor`: the CloudWatch RUM app monitor a stack declares, created in RUM
/// itself ([`rum_app_monitor`]). Visible to the rest of this service's state because the
/// type's own NAME lives here, beside the arm that provisions it (the return-value rules name
/// the type, whose `Id` its create answers).
pub(in crate::state) mod rum_app_monitor;
/// `AWS::S3::Bucket`: the halves of that type's provider the catalogue cannot carry — how a
/// changed declaration reaches a bucket that exists, and how the provider words a refusal.
mod s3_bucket;
/// `AWS::SecretsManager::ResourcePolicy`: the resource-based policy a stack attaches to a
/// secret, attached in AWS Secrets Manager itself
/// ([`secretsmanager_resource_policy`]).
mod secretsmanager_resource_policy;
/// `AWS::SecretsManager::RotationSchedule`: the rotation a stack binds to a secret, put in
/// force in AWS Secrets Manager itself ([`secretsmanager_rotation_schedule`]).
mod secretsmanager_rotation_schedule;
/// `AWS::SecretsManager::Secret`: the secret a stack declares, created in AWS Secrets
/// Manager itself ([`secretsmanager_secret`]).
mod secretsmanager_secret;
/// `AWS::SecretsManager::SecretTargetAttachment`: the connection details of the database a
/// stack attaches to a secret, written into that secret in AWS Secrets Manager itself
/// ([`secretsmanager_secret_target_attachment`]). Visible to the rest of this service's state
/// because the one attribute the type publishes lives here, beside the arm that writes it (the
/// return-value rules name what each type publishes).
pub(in crate::state) mod secretsmanager_secret_target_attachment;
/// `AWS::SSM::PatchBaseline`: the patch baseline a stack declares and the patch groups it
/// registers that baseline for, created in AWS Systems Manager itself
/// ([`ssm_patch_baseline`]). Visible to the rest of this service's state because the type's
/// own NAME lives here, beside the arm that provisions it (the return-value rules name the
/// type whose identity its create answers).
pub(in crate::state) mod ssm_patch_baseline;
mod step_functions_state_machine;
/// The two `AWS::StepFunctions::*` types a stack declares beside a state machine — the
/// VERSION it publishes of one and the ALIAS that routes traffic to versions: created in AWS
/// Step Functions itself ([`step_functions_versions_and_aliases`]). Visible to the rest of
/// this service's state because the types' own NAMES live here, beside the arms that
/// provision them (the naming rules fit the alias's generated name to that service's bound,
/// and the return-value rules name the two whose identity their create answers).
pub(in crate::state) mod step_functions_versions_and_aliases;
/// The two `AWS::WorkSpaces::*` types a stack declares — the CONNECTION ALIAS it redirects a
/// client through and the IP ACCESS CONTROL GROUP it bounds a user's addresses with: created in
/// Amazon WorkSpaces itself ([`workspaces_resources`]). Visible to the rest of this service's
/// state because more than one module answers about those types (the identity in force is the
/// one that service minted, the return-value catalogue publishes each type's attributes, and the
/// replacement rules name the properties a resource of one cannot take anew).
pub(in crate::state) mod workspaces_resources;

/// Custom resources: the provider a template names in a resource's `ServiceToken`, the
/// request CloudFormation sends it on every stack operation touching the resource, and the
/// answer the provider PUTs to the `ResponseURL` the request carries.
pub mod custom_resource;
/// HOOKS: the Hooks this account and Region has activated, which resource action of which
/// stack each one is invoked for, and the verdict its handler gives that action ([`hooks`]).
pub mod hooks;
/// `AWS::CloudFormation::WaitConditionHandle`: the pre-signed write target such a resource
/// IS, which CloudFormation itself mints as the handle's physical id, and the signal document
/// a client PUTs to it ([`wait_condition_handle`]).
pub mod wait_condition_handle;
/// Calling another emulated service in-process: the wires a resource provider reaches an
/// owning service's own handlers over, and how a refusal it answers is read
/// ([`in_process_calls`]).
mod in_process_calls;
pub use in_process_calls::*;

/// The second half of a deployment's walk: the resources it WITHHELD because a resource
/// they read had not published its attributes yet, created once that resource has.
mod deferred;

/// The rest of a TEARDOWN: the resources a deletion left alone because something that
/// depends on them was still being removed, asked about once that removal has answered
/// ([`outstanding_teardown`]).
mod outstanding_teardown;

/// The CLEANUP PHASE of a deployment that REPLACED a resource whose replacement had to be
/// judged first: taking the superseded physical resource down once the replacement is really
/// in force ([`replacement_cleanup`]).
mod replacement_cleanup;

/// WHO owns a resource type, and where each of this algorithm's questions is PUT to the
/// module that owns it ([`Owner`], its own methods and the type-to-owner lookup
/// [`owner_for`], in a file of their own so adding a type's arms does not grow this one).
mod owner;
// Re-exported as far as the one reading outside this module needs it and no further: the type
// a provisioning question is asked of is this service's state's own
// ([`crate::state::change_plan`] asks which types have an owner at all).
pub(in crate::state) use owner::*;

/// The MODEL VALIDATION a resource provider runs on the declaration it is handed before it
/// calls the service that owns the type, and the schema validator's own sentence for a
/// property that type's schema marks required which the declaration does not carry
/// ([`model_validation`]).
mod model_validation;

/// The success signals the INSTANCES of a signalled resource send: what releases the
/// resource-signal wait of a resource whose signals come from the instances it consists of
/// ([`instance_signals`]).
mod instance_signals;
/// Carrying out the BATCHED replacement of an Auto Scaling group's instances an
/// `UpdatePolicy`'s `AutoScalingRollingUpdate` asks an update for ([`rolling_update`]).
pub mod rolling_update;
/// The DEPLOYMENT WALK's own helpers — what a create or an update reads about each
/// declaration before it asks the service that owns it ([`deployment_walk`]). Their own file
/// so this module stays inside the length the build holds every file to.
mod deployment_walk;
use deployment_walk::*;
/// Re-pointing a deployment's stand-ins at the identifiers the owning services MINTED: what
/// brings a declaration, and the identity of the resource it names, into step with what each
/// create really answered ([`repointing`]).
mod repointing;
/// How an owning service's own refusal is WORDED on the resource's event: the diagnostic its
/// SDK would have carried, the handler error class it falls in, and the two refusals
/// CloudFormation words itself (a name another stack manages, a call the service role is
/// denied).
mod sdk_diagnostics;
/// What a deployment does to ONE resource whose change the service that owns it refused:
/// whose work putting it back is, and the events that report it ([`failed_resource`]).
mod failed_resource;
use failed_resource::*;
pub(crate) use sdk_diagnostics::*;
use repointing::*;

/// AWS's reserved tag-key namespace: "the `aws:` prefix is reserved for AWS use". Matched
/// case-insensitively, as the services that refuse it match it.
pub(super) const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// Whether `key` is one of the three tags CloudFormation records on every resource it
/// provisions ([`STACK_NAME_TAG`], [`STACK_ID_TAG`], [`LOGICAL_ID_TAG`]).
///
/// They sit inside the namespace [`is_reserved_tag_key`] names, and that is the point: they
/// are AWS's own tags, which CloudFormation — not a caller — sets. So a provider whose owning
/// service admits the reserved namespace on the in-process path it is called over sends these
/// three and drops every OTHER reserved key, which is a caller's to have supplied.
pub(super) fn is_stack_provenance_tag(key: &str) -> bool {
    [STACK_NAME_TAG, STACK_ID_TAG, LOGICAL_ID_TAG].contains(&key)
}

/// Whether `key` is in that namespace — the ONE reading of the rule for the per-type providers
/// beside this algorithm, so a second provider cannot come to read it differently.
///
/// A service refuses such a key on every call that takes a CALLER's tag set ("Your TagKey
/// cannot be prefixed with aws:"), and the three `aws:cloudformation:*` tags AWS sets from
/// inside itself have no public call to set them through — so a provider whose owning service
/// does not tell a caller's request from a provisioning one leaves them off rather than sending
/// them to be refused: a deployment must not fail over tags CloudFormation adds of its own
/// accord. A provider whose owning service DOES tell the two apart sends them, and the
/// resource carries them ([`is_stack_provenance_tag`]).
/// ([`super::provisioner::Provisioner::applicable_tags`] is the catalogue's own reading of it,
/// for the types it carries.)
pub(super) fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// Those of a propagated tag set an owning service's own tagging call will TAKE: every key
/// outside the reserved namespace ([`is_reserved_tag_key`]).
pub(super) fn applicable_tags(propagated: &[(String, String)]) -> Vec<(String, String)> {
    propagated
        .iter()
        .filter(|(key, _)| !is_reserved_tag_key(key))
        .cloned()
        .collect()
}

/// `name` with its initial character LOWER-cased, which is the one rule that turns a resource
/// type's property name into the API member it is (`LoggingConfiguration` ->
/// `loggingConfiguration`, `FunctionArn` -> `functionArn`, `DynamoDBv2` -> `dynamoDBv2`).
///
/// A CloudFormation resource type's properties are the API members of the resource it wraps with
/// their initial upper-cased, so the two halves of that rule are the whole of the mapping for a
/// type whose API takes its own members as the declaration spells them. They live here, ONCE,
/// because every per-type arm that maps a declaration this way needs them and a second copy can
/// case one name differently: `iot_topic_rule` and `step_functions_state_machine` take them from
/// here, and the copies in `ecs_task_definition` and `appsync_resources` are to be migrated onto
/// them, each in the change that owns its type.
pub(super) fn lower_camel(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// `name` with its initial character UPPER-cased — the inverse of [`lower_camel`], which is how
/// an answer an owning service gave in its own member names reads back in the type's property
/// vocabulary.
pub(super) fn upper_camel(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The tags a declared resource's owning service will STORE, for a service that admits the
/// reserved namespace on the in-process path this module calls it over: the ones the
/// declaration asks for and the ones CloudFormation propagates
/// ([`super::provisioner::tags_of`]), less every key in that namespace which is not
/// CloudFormation's own.
///
/// The three records CloudFormation keeps about a resource it provisioned
/// ([`is_stack_provenance_tag`]) TRAVEL, so the owning service's own read of the handle a
/// stack publishes reports them. Every OTHER reserved key is filtered out here as well,
/// though no declaration reaches this point carrying one: a declaration claiming a key of
/// that namespace fails the resource before any of this
/// ([`super::stack_tags::declared_resource_tag_refusal`]), so what this filter keeps out is a
/// key that got into the propagated set by some other route.
///
/// The ONE reading of that split for the per-type providers beside this algorithm, so a later
/// change to it cannot be applied to some of them and not the rest. A provider whose owning
/// service refuses the namespace to EVERY caller drops all of it instead
/// ([`applicable_tags`], and [`dynamodb_table`]'s own reading of the same rule).
pub(super) fn storable_tags(
    properties: &Value,
    propagated: &[(String, String)],
) -> Vec<(String, String)> {
    crate::state::provisioner::tags_of(properties, propagated)
        .into_iter()
        .filter(|(key, _)| is_stack_provenance_tag(key) || !is_reserved_tag_key(key))
        .collect()
}

/// The tag KEYS CloudFormation itself gave the resource `logical_id` names BEFORE this
/// deployment: the ones the declaration in force until now asked for, and the ones the stack
/// propagated then ([`StackProvenance::tags_applied_before`]).
///
/// It is the set a re-tagging arm may REMOVE a key from. CloudFormation reconciles the tags it
/// is the SOURCE of: it puts the set it now states in force and takes away the keys it gave the
/// resource and no longer states. A key outside that set was put on the resource through the
/// owning service's own tagging call — `lambda:TagResource` on a function's ARN, say — and is
/// none of CloudFormation's to take away, so an in-place update leaves it exactly where it is.
///
/// `declared_before` is the resource's declaration as the deployment in force until now left
/// it; a resource this deployment ADOPTS was tagged by no deployment at all, so nothing on it
/// is CloudFormation's and the set is empty.
pub(super) fn tag_keys_applied_before(
    stack: &StackProvenance,
    logical_id: &str,
    declared_before: &Value,
) -> BTreeSet<String> {
    if stack.adopted.contains(logical_id) {
        return BTreeSet::new();
    }
    storable_tags(declared_before, &stack.tags_applied_before(logical_id))
        .into_iter()
        .map(|(key, _)| key)
        .collect()
}

/// One tag set as the `[{Key, Value}]` LIST most AWS models spell a `Tag` with — Amazon
/// DynamoDB's `CreateTable$Tags` and AWS Secrets Manager's `CreateSecret$Tags` among them.
///
/// The ONE rendering of that form for the per-type providers beside this algorithm, so two of
/// them cannot come to write the same shape differently. A service whose model spells the
/// members otherwise (AWS Step Functions' `key`/`value`) renders its own.
pub(super) fn key_value_tag_list(tags: &[(String, String)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| serde_json::json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// One POLICY DOCUMENT as the TEXT a string member takes it: a service that models a resource
/// policy as a string ("The `FileSystemPolicy` that you're creating", `PutFileSystemPolicy`'s
/// own `Policy`/`policy`) takes the document's JSON text, while a template may declare it
/// either as a document or as a string already.
///
/// The ONE rendering of that for the per-type providers beside this algorithm, so two of them
/// cannot come to send the same declared document differently.
pub(super) fn policy_document_text(policy: &Value) -> String {
    match policy {
        Value::String(text) => text.clone(),
        document => document.to_string(),
    }
}

/// Whether two tag sets are the same SET: a tag set is keyed by its keys, so the order the two
/// were read in says nothing about whether they agree.
///
/// Read by every provider that RECONCILES a tag set — one that asks the owning service what
/// the resource carries before writing ([`s3_bucket::retag`], [`nested_stack::retag`]) — so
/// one comparison serves them all.
pub(super) fn tag_sets_agree(
    in_force: &[(String, String)],
    wanted: &[(String, String)],
) -> bool {
    in_force.len() == wanted.len()
        && wanted.iter().all(|(key, value)| {
            in_force
                .iter()
                .any(|(held, carried)| held == key && carried == value)
        })
}

/// The awsJson media types the services this module calls speak, named once here because
/// [`call_json_rpc`] takes the one the called service's own model declares: an answer is
/// rendered in it, and a call written in the other version is not the wire that service
/// publishes.
pub(super) const AWS_JSON_1_0: &str = "application/x-amz-json-1.0";
pub(super) const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The media type a REST-JSON service's requests and answers carry
/// ([`call_rest_json`]): a `restJson1` service publishes `application/json`, not one of
/// the awsJson versions above.
pub(super) const REST_JSON: &str = "application/json";

/// The media type a REST-XML service's requests and answers carry ([`call_rest_xml`]): a
/// `restXml` service (Amazon Route 53) takes an XML document rather than a JSON one.
pub(super) const REST_XML: &str = "application/xml";

/// AWS Secrets Manager's signing name and `X-Amz-Target` prefix, from its model
/// (`sigv4Name: secretsmanager`, service shape `secretsmanager`), which speaks `awsJson1_1`.
///
/// Here rather than in one of the modules that call it, because more than one provisions a
/// resource of that service: the SECRET itself ([`secretsmanager_secret`]), the rotation
/// configured on it ([`secretsmanager_rotation_schedule`]) and the resource policy attached
/// to it ([`secretsmanager_resource_policy`]), which have to address the same service the
/// same way.
pub(super) const SECRETSMANAGER_SIGNING_NAME: &str = "secretsmanager";
/// See [`SECRETSMANAGER_SIGNING_NAME`].
pub(super) const SECRETSMANAGER_TARGET_PREFIX: &str = "secretsmanager";

/// Call one AWS Secrets Manager operation on the awsJson1_1 wire its model declares.
///
/// The operation is STATED to the call rather than read back off the target, because it is what
/// says which of this service's providers made it: the rotation schedule's own provider words
/// another diagnostic shape than the rest (the per-provider table in [`sdk_diagnostics`]), and
/// that table is keyed by the operation the refused call named. Every caller here already names
/// the operation it is making, so nothing is invented for it.
pub(super) async fn call_secretsmanager(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        SECRETSMANAGER_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{SECRETSMANAGER_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

/// What the service that owns a resource answered when it created it.
///
/// `physical_resource_id` is set only by a type whose id that service ASSIGNS (an FIS
/// experiment template's `EXT…`, an AWS WAF Classic IPSet's `IPSetId`), which no naming rule
/// could have computed: it replaces the computed id, because it is what `Ref` resolves to
/// and what a client calls the service with. For every other type the computed id IS the one
/// the resource was created under (a queue's name, a cluster's name), so the arm leaves it
/// alone.
#[derive(Debug, Clone, Default)]
pub(super) struct Created {
    pub(super) physical_resource_id: Option<String>,
    pub(super) attributes: BTreeMap<String, String>,
}

impl Created {
    /// What a create that reported only ATTRIBUTES answered: the resource keeps the
    /// physical id the naming rules computed.
    pub(super) fn attributes(attributes: BTreeMap<String, String>) -> Self {
        Self {
            physical_resource_id: None,
            attributes,
        }
    }
}

/// The tag key CloudFormation records the NAME of the stack a resource belongs to under,
/// on the resource itself.
pub const STACK_NAME_TAG: &str = "aws:cloudformation:stack-name";
/// The tag key it records that stack's ID under.
pub const STACK_ID_TAG: &str = "aws:cloudformation:stack-id";
/// The tag key it records the resource's LOGICAL id in that stack under.
pub const LOGICAL_ID_TAG: &str = "aws:cloudformation:logical-id";

/// The stack a deployment is provisioning for, as far as the resources it creates are
/// concerned: the identity CloudFormation records ON each of them, and the stack-level tags
/// it propagates TO each of them. The Region those resources live in travels beside this as
/// [`reconcile`]'s own argument, because it is also what the credential scope of every call
/// this module makes names.
///
/// ## The rule this carries
///
/// CloudFormation does not only create a stack's resources — it TAGS them. The stack-level
/// `Tags` a stack operation supplies are "propagated to the resources that CloudFormation
/// creates in the stack", and CloudFormation adds three tags of its own naming the stack
/// and the resource's place in it ([`STACK_NAME_TAG`], [`STACK_ID_TAG`],
/// [`LOGICAL_ID_TAG`]). So the owning service's own tag read on the handle a stack
/// publishes for a resource answers with those tags — which is what tag-based cost
/// allocation, tag-based access control and anything keying off `aws:cloudformation:*` see.
///
/// Applying them is PER TYPE, in [`super::provisioner`], because the tag set reaches each
/// owning API its own way (a `Tags` member of the create, a map, a tagging call of its own);
/// what is the same for every type is the set itself, which is [`Self::tags_for`].
#[derive(Debug, Clone, Default)]
pub struct StackProvenance {
    /// `Stack$StackName`.
    pub stack_name: String,
    /// `Stack$StackId`.
    pub stack_id: String,
    /// The stack-level `Tags` in force, in the order the stack records them.
    pub tags: Vec<(String, String)>,
    /// The stack-level `Tags` the resources of this stack CARRY as this deployment starts —
    /// the set a previous deployment propagated to them — where this deployment puts a
    /// different one in force.
    ///
    /// It is what says which keys are CLOUDFORMATION's to take away: a reconciliation removes
    /// the keys it applied and no longer states ([`tag_keys_applied_before`]), so a tag set on
    /// the resource through the owning service's own tagging call stays where it is while one
    /// the stack no longer states is dropped.
    ///
    /// Set by the operations that deploy a client's tag set (`UpdateStack`,
    /// `ExecuteChangeSet`). `None` everywhere else, and then the set in force is [`Self::tags`]
    /// itself: a create has propagated nothing yet, and a rollback, a resumption and a revert
    /// put back a tag set the stack's resources already carry.
    pub tags_in_force: Option<Vec<(String, String)>>,
    /// The `Capabilities` in force on the stack — what the operation deploying it
    /// ACKNOWLEDGED. Carried because a resource that is itself a STACK is created under the
    /// parent operation's acknowledgement ("if you have IAM resources in nested stacks, you
    /// must specify CAPABILITY_IAM"), which CloudFormation does not ask for a second time.
    pub capabilities: Vec<String>,
    /// Whether the deployment in force on the stack runs in the EXPRESS deployment mode,
    /// which is part of how a failure of these resources is REPORTED: the mode names itself
    /// in the summary of what could not be created
    /// ([`super::create_action`]).
    pub express: bool,
    /// Which physical resource names the live stacks of the Region already manage, and which
    /// stack manages each ([`super::physical_name::ManagedName`]).
    ///
    /// CloudFormation holds that record itself, so a create the owning service refused
    /// because the name is already in use is reported in CLOUDFORMATION's own words, naming
    /// the stack that holds the name, rather than as that service's report about its own
    /// namespace ([`already_managed_reason`]). The operation that deploys the stack reads the
    /// index under the store lock
    /// ([`super::ComAmazonawsCloudformationCloudformationState::managed_physical_names`]),
    /// since the walk itself holds none.
    ///
    /// EMPTY where the deployment re-creates only resources the stack ALREADY owned — its own
    /// rollback, its continued rollback, a revert — because those names are this stack's and
    /// so collide with no other stack's.
    ///
    /// SHARED: one read per Region answers every deployment one request sets off
    /// ([`super::physical_name::ManagedNames`]).
    pub managed_names: super::physical_name::ManagedNames,
    /// What each resource of the template being deployed WAITS FOR
    /// ([`super::template::direct_dependencies`]).
    ///
    /// The walk reads it to decide whether a resource can be created AT ALL YET: a resource
    /// that depends on one whose own wait is still open — a CUSTOM RESOURCE whose provider
    /// has not answered, whose `Data` is what an `Fn::GetAtt` on it resolves against — is
    /// not asked of anybody in this pass, because the declaration that would be sent is not
    /// resolved yet ([`deferred`]). EMPTY is a relation the caller does not know, and then
    /// nothing is held back.
    pub dependencies: Dependencies,
    /// The `Properties` each resource of the template being deployed DECLARES, exactly as the
    /// template wrote them — intrinsic functions unevaluated ([`Declarations`]).
    ///
    /// It is what tells a value a declaration itself WROTE from one a reference to another
    /// resource put there, which is the whole of what a re-pointing may rewrite
    /// ([`repoint_references`]): the two are indistinguishable once the declaration is
    /// resolved, since a stand-in is often the NAME a resource was declared under and any
    /// declaration may state that same string for a value of its own (a tag value naming the
    /// application a run belongs to).
    ///
    /// EMPTY for a deployment that deploys RECORDS rather than declarations — a rollback, a
    /// resumption, a revert — which holds no declaration to compare against, and then every
    /// value is re-pointed as a reference, exactly as it was before this was read.
    pub declarations: Declarations,
    /// Whether a resource whose change this deployment could not carry through is rolled
    /// back INDIVIDUALLY and reported as such ([`roll_back_failed_resource`]).
    ///
    /// CloudFormation puts a resource whose change its provider refused back the way it was
    /// either way. What differs is WHOSE work that is: a deployment whose stack goes on to
    /// roll back reports the revert as part of that rollback, as the resource's own update
    /// reaching its terminal status; one whose stack RESTS in the failed status
    /// (`DisableRollback`) has no such rollback to report it, so the resource's own
    /// `UPDATE_ROLLBACK_*` transitions are what say the failed resource was put back.
    ///
    /// Set by the operation that deploys a CHANGED template (`UpdateStack`,
    /// `ExecuteChangeSet`), from the setting in force on the stack. Every other deployment
    /// reverts nothing ([`FailedResourceRevert::None`]): a rollback, a resumption and a
    /// revert ARE the putting back, and a create has no previous configuration of a resource
    /// to put back.
    pub failed_resource_revert: FailedResourceRevert,
    /// Whether the DECLARATIONS of this deployment can be resolved AGAIN once a value they
    /// read has moved — which is what lets the walk WITHHOLD a resource whose declaration
    /// reads an attribute this deployment's own change to another resource has just moved, and
    /// deploy it with the values in force then ([`deferred::resume`] resolves them through
    /// [`super::StoredStack::resolve_deferred_declarations`]).
    ///
    /// Set by the operation that deploys a TEMPLATE over resources the stack already has
    /// (`UpdateStack`, `ExecuteChangeSet`): the pending deployment it holds is what that
    /// re-resolution reads. Every other deployment deploys RECORDS rather than declarations —
    /// a rollback, a resumption and a revert put back the configuration the stack already had,
    /// which no re-resolution could produce — so nothing is withheld for one of those: a
    /// resource withheld there would be a resource nothing ever deploys.
    pub declarations_resolve_again: bool,
    /// The pre-condition on PUBLISHING this deployment's exports, where the deploying
    /// operation has one ([`super::exports::ExportPublication`]).
    ///
    /// Asked by this walk, once its changes have been made and BEFORE it takes down anything
    /// the deployment supersedes, because a deployment the pre-condition stops is one
    /// CloudFormation carries nothing of through — that file records the whole of why. `None`
    /// is a deployment with no such pre-condition (a create has no exports in force to
    /// withdraw, a rollback and a revert put back what was published), and then nothing is
    /// asked here.
    pub publication: Option<::std::sync::Arc<super::exports::ExportPublication>>,
    /// The resources of this deployment whose DECLARATION reads an attribute nothing publishes
    /// yet ([`super::StoredStack::declarations_reading_unpublished_attributes`]).
    ///
    /// A declaration is resolved into the document the owning service is asked for BEFORE the
    /// walk starts, and a read with nothing to resolve against leaves no member at all
    /// ([`super::template::resolve_properties`] drops a value it cannot evaluate). The value is
    /// not missing, though — it is the one a resource this same deployment creates goes on to
    /// publish — so creating the reader in the pass that publishes it would ask its service for
    /// a resource configured with less than the declaration states. Such a resource is
    /// therefore WITHHELD exactly as one waiting on a dependency still coming up is
    /// ([`awaits_a_dependency`]) and created by the pass that resolves the declarations again
    /// ([`deferred::resume`]).
    ///
    /// EMPTY for a deployment that deploys RECORDS rather than declarations — a rollback, a
    /// resumption, a revert — which has no declaration to resolve a second time, so nothing is
    /// withheld for one of those.
    pub reads_unpublished_attributes: BTreeSet<String>,
    /// Whether this deployment puts a DIFFERENT stack-level tag set in force than the one the
    /// resources it holds carry — so the tags above are a change to every one of them.
    ///
    /// The stack's tags are the tags of the resources it manages ("CloudFormation also
    /// propagates these tags to resources in the stack"), so a deployment that states them
    /// differently CHANGES every resource the stack holds whose type a service tags, under the
    /// `Tags` attribute rather than under `Properties` — which is why such a resource reports
    /// its own update even where its declaration is untouched ([`reconcile`]). This is the
    /// same comparison the PLAN of such a deployment makes
    /// ([`super::change_plan::tag_changes`]), read off the stack's own tag sets
    /// ([`super::same_tags`]), so a plan and its execution cannot disagree about which
    /// resources a tag change touches.
    ///
    /// Set by the operations that deploy a client's tag set (`UpdateStack`,
    /// `ExecuteChangeSet`). `false` everywhere else: a create tags the resources it creates as
    /// it creates them, and a rollback, a resumption and a revert put back a configuration the
    /// stack's resources already carry.
    pub tags_changed: bool,
    /// The logical ids this deployment ADOPTS: resources that already exist in the services
    /// that own them, which this deployment brings under the stack's management
    /// ([`super::resource_import`]).
    ///
    /// Nothing CREATED such a resource, so the tags CloudFormation gives a resource it
    /// provisions were never applied to it: a resource comes under the stack's management with
    /// the stack's own tags and the three records naming the stack and its place in it
    /// ([`StackProvenance::tags_for`]), so that set is applied to it as it is adopted — and
    /// since adopting it is what makes the resource the STACK's, applying that set is a change
    /// to it, which its own status and events report as the update it is, while the operation
    /// as a whole stays the import it is ([`reconcile`]).
    ///
    /// Set by `ExecuteChangeSet`, the one call that adopts anything; EMPTY for every other
    /// deployment, which creates and changes resources rather than adopting them — and for
    /// every later deployment over the adopted resource, which is one the stack HAS by then.
    pub adopted: BTreeSet<String>,
    /// The resources this deployment asks the owning service for the declared configuration
    /// of AGAIN, even where the stack's record already states it.
    ///
    /// A change to a resource that exists is not one call but several — a function's
    /// configuration and its deployment package are two — so a change the owning service
    /// refused PART WAY leaves the resource carrying some of it while the stack's record
    /// still states the configuration in force before it ([`carry_forward`]). CloudFormation
    /// puts such a resource back the only way it can: by declaring the previous
    /// configuration again in that service. That re-declaration reads everything the
    /// configuration points at — an `AWS::Lambda::Function`'s `Code` is fetched from Amazon
    /// S3 again — so a rollback the owning service will not take is a rollback that FAILED,
    /// reported as such, rather than one reported complete over a call nobody made.
    ///
    /// Filled by the ROLLBACK of a failed update and by the resumption of a rollback that
    /// failed, from the resources the walk that failed reported as part-changed
    /// ([`Materialised::part_changed`]). EMPTY for every deployment that deploys a
    /// TEMPLATE, which asks those services for what its declarations state and compares
    /// that with the records to decide what changed.
    pub reapplied: BTreeSet<String>,
    /// The resources of this deployment whose new physical resource is still being JUDGED:
    /// the operation in flight is held at a resource-signal wait of theirs that has not
    /// received the signals it waits for ([`super::wait_conditions`]).
    ///
    /// Such a resource is not in force yet — "CloudFormation doesn't proceed with a stack
    /// creation or update until resources receive the required number of signals or the
    /// timeout period is exceeded" — so the physical resource it REPLACES is not taken down
    /// by this walk: the cleanup of what a deployment supersedes belongs to the phase after
    /// the change has gone through ("the stack update was successful, but CloudFormation is
    /// cleaning up the old resources"), and a deployment the signals go on to reject never
    /// reaches it. [`reconcile`] holds those records back for the pass that takes them down
    /// once the replacement really is in force
    /// ([`super::StoredStack::owes_a_replacement_cleanup`]).
    ///
    /// Read off the stack with the store locked ([`super::StoredStack::provenance`]), like
    /// every other member here, so the walk judges the waits the operation really opened.
    pub gated_by_signals: BTreeSet<String>,
    /// The Hooks this account and Region has ACTIVATED, which this deployment's resources are
    /// judged by ([`hooks::ActivatedHook`]).
    ///
    /// A Hook is a record of the account and Region rather than part of the template being
    /// deployed, so it is read off the store under the lock
    /// ([`super::ComAmazonawsCloudformationCloudformationState::activated_hooks`]) exactly as
    /// [`Self::managed_names`] is: the walk itself holds none, so the Hooks it is held to are
    /// the ones activated when the deployment began.
    ///
    /// Set by the operations that deploy a template a client SUBMITTED (`CreateStack`,
    /// `UpdateStack`, `ExecuteChangeSet`, and the pass that resumes a withheld resource of one
    /// of those deployments). EMPTY for a deployment that puts RECORDS back — a rollback, a
    /// resumption, a revert — which asks for no resource action a Hook judges: what those
    /// deploy is the configuration the stack's resources already had.
    pub hooks: Vec<hooks::ActivatedHook>,
    /// The stack OPERATION those Hooks judge, where this deployment is one a Hook judges
    /// ([`hooks::StackOperation`]).
    ///
    /// A Hook whose `TargetOperations` names the STACK is invoked once per stack OPERATION
    /// rather than once per resource of it, so its presence here is what says this walk is
    /// that operation's first pass: it carries the action the operation performs, the status
    /// its events are recorded under and the processed template it deploys.
    ///
    /// Set by the operations that deploy a template a client SUBMITTED (`CreateStack`,
    /// `UpdateStack`, `ExecuteChangeSet`). `None` for the pass that resumes a withheld
    /// resource of one of those deployments — the operation has already been judged — and for
    /// a deployment that puts RECORDS back, which asks for no action a Hook judges.
    pub stack_operation: Option<hooks::StackOperation>,
    /// Whether this deployment PUTS BACK a configuration the stack's resources already
    /// carried — the rollback of a failed operation, the resumption of one, the revert of a
    /// failed update — rather than deploying a configuration a client submitted.
    ///
    /// It is what says, of a resource that is itself a STACK, whether a child resting in the
    /// status its OWN rollback left is the state being asked for: a nested stack whose update
    /// failed rolls itself back to the configuration it had, so a parent putting that same
    /// configuration back finds the child already in it
    /// ([`nested_stack::readiness`]) — while a parent deploying a client's revision over such
    /// a child is asking for something the child has not come up in, which fails the parent's
    /// resource.
    ///
    /// Set by the operations that drive a stack's own rollback (`settle_due_rollbacks`,
    /// `RollbackStack`, `ContinueUpdateRollback`); `false` for every deployment of a submitted
    /// template, which is what `CreateStack`, `UpdateStack` and `ExecuteChangeSet` deploy.
    pub putting_back: bool,
    /// The Lambda ALIASES of the template being deployed whose declaration hands their traffic
    /// shift to a CodeDeploy DEPLOYMENT, with what each one's `UpdatePolicy` states
    /// ([`crate::state::codedeploy_alias_update::DeclaredAliasUpdate`]).
    ///
    /// The walk reads it to decide how an alias's change is carried out AT ALL: such an alias
    /// is not moved by CloudFormation — the deployment the policy asks for is what moves it,
    /// and the resource's update is finished only when CodeDeploy reports that deployment
    /// succeeded ([`codedeploy_alias_deployment`]).
    ///
    /// Read off the stack with the store locked ([`super::StoredStack::provenance`]) like every
    /// other member here, so the walk is held to the policies the deployment in flight really
    /// carries; EMPTY for a deployment that deploys RECORDS rather than declarations, which
    /// holds no declaration to read a policy off.
    pub alias_updates: Vec<super::codedeploy_alias_update::DeclaredAliasUpdate>,
    /// The Auto Scaling GROUPS of the template being deployed whose `UpdatePolicy` states what
    /// the update of the group itself does about its instances, with what each one's policy
    /// states ([`crate::state::group_update_policy::DeclaredGroupUpdate`]).
    ///
    /// The walk reads it to decide what a changed group owes BESIDE its own configuration
    /// change: a group whose policy asks for an instance refresh has one started in the owning
    /// service for every change to the configuration it launches from, and a policy
    /// CloudFormation refuses fails the group's update ([`instance_refresh`]).
    ///
    /// Read off the stack with the store locked, and EMPTY for a deployment that deploys
    /// RECORDS rather than declarations, for the reason the alias updates above records.
    pub group_updates: Vec<super::group_update_policy::DeclaredGroupUpdate>,
}

/// Whether THIS deployment is what puts back a resource whose change it could not carry
/// through ([`roll_back_failed_resource`]).
///
/// CloudFormation does not leave such a resource half-changed: the configuration in force
/// before the deployment is declared again in the service that owns it. WHOSE work that is
/// is what the variants separate, because that follows from what becomes of the stack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FailedResourceRevert {
    /// Not this deployment's work. Either the stack ROLLS BACK, and that rollback is what
    /// declares the previous configuration again in the owning services
    /// ([`StackProvenance::reapplied`] carries the resources it has to ask for) — so putting
    /// the resource back here would make that call twice and report it before the rollback it
    /// belongs to; or this deployment IS the putting back (a rollback, a resumption, a
    /// revert); or it is a CREATE, where a resource that failed has no earlier configuration
    /// of its own to go back to.
    #[default]
    None,
    /// The revert is the RESOURCE's alone: the stack rests in the failed status
    /// (`DisableRollback`), so there is no rollback of the stack's own to report it and the
    /// resource's `UPDATE_ROLLBACK_IN_PROGRESS`/`UPDATE_ROLLBACK_COMPLETE` transitions are
    /// what say it was put back.
    OfTheResourceAlone,
}

impl StackProvenance {
    /// The tags CloudFormation applies to the resource `logical_id` names: the stack's own,
    /// then the three CloudFormation records itself — which are CloudFormation's to set, so
    /// a stack tag spelled with one of those reserved keys does not displace them.
    ///
    /// A tag with an empty key is not a tag and is left out, and a key stated twice keeps
    /// its first position with the later value, so what reaches an owning service is a
    /// well-formed tag set however the stack itself was tagged.
    pub fn tags_for(&self, logical_id: &str) -> Vec<(String, String)> {
        self.resource_tags(&self.tags, logical_id)
    }

    /// The tags CloudFormation had applied to that resource BEFORE this deployment: the
    /// stack-level set in force until now ([`Self::tags_in_force`]) and the same three
    /// records, which every deployment of the stack applies.
    ///
    /// This is the set a re-tagging arm may take a key AWAY from
    /// ([`tag_keys_applied_before`]), which is why the set before the deployment is kept
    /// beside the one it puts in force.
    pub fn tags_applied_before(&self, logical_id: &str) -> Vec<(String, String)> {
        let in_force = self.tags_in_force.as_deref().unwrap_or(&self.tags);
        self.resource_tags(in_force, logical_id)
    }

    /// [`Self::tags_for`] over a stated stack-level tag set, so the set this deployment puts
    /// in force and the one in force before it are built by the one rule.
    fn resource_tags(
        &self,
        stack_tags: &[(String, String)],
        logical_id: &str,
    ) -> Vec<(String, String)> {
        let mut tags: Vec<(String, String)> = Vec::new();
        let mut put = |key: &str, value: &str| {
            if key.is_empty() {
                return;
            }
            match tags
                .iter_mut()
                .find(|(existing, _)| existing.as_str() == key)
            {
                Some((_, held)) => *held = value.to_string(),
                None => tags.push((key.to_string(), value.to_string())),
            }
        };
        for (key, value) in stack_tags {
            put(key, value);
        }
        put(STACK_NAME_TAG, &self.stack_name);
        put(STACK_ID_TAG, &self.stack_id);
        put(LOGICAL_ID_TAG, logical_id);
        tags
    }
}

/// What deploying a stack's template left its resources as.
#[derive(Debug, Clone, Default)]
pub struct Materialised {
    /// The stack's resources, in the order the template declares them: each one as
    /// [`super::template::provision`] computed it, with `materialised` set and any
    /// attribute the owning service reported for it applied.
    pub resources: Vec<StoredResource>,
    /// The reason the stack cannot reach its completed status: an owning service refused
    /// to create one of the resources, or to delete one the deployment replaced, or
    /// CloudFormation itself refused the deployment before any service was asked anything.
    /// `None` when every resource this emulator provisions was created.
    ///
    /// This is the STACK-level reason, and WHOSE failure it was decides what it says. A
    /// resource an owning service refused is reported as the summary of which logical
    /// resources failed ([`super::resource_failure_summary`]), with why each one failed on
    /// that resource's own transition ([`ResourceTransition::reason`]). A deployment
    /// CLOUDFORMATION refused — a dynamic reference it could not resolve
    /// ([`super::dynamic_references::resolve_declared`]) — is its own diagnostic: no
    /// resource was asked of anybody, so there is no resource whose failure it could be
    /// summarising.
    pub failure: Option<String>,
    /// Whether that failure is one CLOUDFORMATION itself reached in the stage that resolves
    /// the declarations' dynamic references, before anything was asked of any owning service
    /// ([`super::dynamic_references::resolve_declared`]).
    ///
    /// It decides how the failure is REPORTED, which is why it travels beside the reason
    /// rather than being re-derived from its text: no resource of this deployment has an
    /// event that could carry a diagnostic about the template, so the stack's own failed
    /// event is the one report of it
    /// ([`super::StoredStack::fail_transition_on_template`]) — the same report the stages
    /// that process the template and validate it before provisioning already get. `false`
    /// for a failure the resources are what reached, whose own refusals are on those
    /// resources' events.
    pub diagnosed: bool,
    /// Every resource transition this deployment made, oldest first — the stack's
    /// per-resource event records.
    pub transitions: Vec<ResourceTransition>,
    /// The resources this deployment CREATED whose owning service does not report them
    /// ready yet, and the ones it DELETED whose owning service still holds them: the call
    /// was accepted and has not been carried out, so CloudFormation holds the resource — and
    /// the operation — open until that service says otherwise
    /// ([`super::stabilising`]).
    pub stabilising: Vec<Stabilising>,
    /// The resources whose configuration change the owning service was ASKED for and
    /// REFUSED, so the resource may be PART-CHANGED: a change reaches that service as
    /// several calls (a function's configuration and its deployment package are two), and a
    /// refusal part way through leaves the resource carrying some of the change while the
    /// stack's record still states what it had ([`carry_forward`]).
    ///
    /// What the ROLLBACK of this deployment has to declare again in those services whatever
    /// the records say ([`StackProvenance::reapplied`]). A resource this deployment never
    /// asked about — one whose type has no in-place update path, one whose declaration
    /// CloudFormation itself refused — cannot be part-changed and is not here: there is
    /// nothing in any service to put back for it.
    pub part_changed: BTreeSet<String>,
    /// The resources the owning service does not HOLD: the logical ids whose configuration
    /// change it refused in the not-found class ([`HANDLER_ERROR_NOT_FOUND`]) and whose own read
    /// then answered that it no longer holds the resource ([`ActualConfiguration::Gone`]).
    ///
    /// There is no resource under that identifier for any call of the change to have altered, so
    /// the resource is not part-changed, and no call in the other direction can alter one either:
    /// the ROLLBACK of this deployment asks that service for nothing about it and re-declares
    /// nothing there — the record already states the configuration in force before the deployment
    /// ([`carry_forward`]) — and reports the resource back the way it was, under the identity it
    /// still carries
    /// ([`super::outstanding_revert::OwedRollback::absent_from_owning_service`] carries them to
    /// the rollback that reports it).
    ///
    /// A resource that service DOES hold is not here however its change was refused: whatever
    /// that refusal was about, the resource is there to be put back, and the rollback declares
    /// its previous configuration again like any other.
    pub absent_from_owning_service: BTreeSet<String>,
    /// The resources whose REPLACEMENT the owning service refused: the logical ids whose create
    /// this walk issued for a resource the stack already had and that service would not make.
    ///
    /// Nothing of the resource that EXISTS was touched for one of these — the only call made was
    /// the create of the replacement, which was refused — so the rollback of such a resource has
    /// nothing to put back and asks its owning service for nothing. It is still a resource that
    /// rollback put back, and the event that says so is the one a client reading the stream waits
    /// for before it retries ([`super::outstanding_revert::OwedRollback::blocked_replacements`]
    /// carries them to the rollback that reports it).
    pub blocked_replacements: BTreeSet<String>,
    /// The resources whose declared change the OWNING SERVICE cannot make at all, by the
    /// refusal its provider answered with ([`CREATE_ONLY_PROPERTY`]).
    ///
    /// Nothing anywhere was changed for such a resource — the property it states differently is
    /// one that service fixes when the resource is created, and it publishes no call that
    /// states it for a resource that exists — so there is nothing to put back, and nothing a
    /// rollback could put back either: the REVERT is the same change in the other direction,
    /// which has no call any more than the change itself had. The rollback of such a resource
    /// therefore cannot be carried out
    /// ([`super::outstanding_revert::fail_unappliable_reverts`] reports it as the failure it
    /// is), which is what leaves the stack in `UPDATE_ROLLBACK_FAILED` — the state
    /// `ContinueUpdateRollback` resumes from — rather than reporting a rollback nothing
    /// performed as complete.
    pub unappliable_change: ::std::collections::BTreeMap<String, String>,
    /// The physical resources this deployment SUPERSEDED and did NOT take down: the old half
    /// of a replacement whose new physical resource is not in force yet, because the
    /// operation is held at a resource-signal wait of that resource's own
    /// ([`StackProvenance::gated_by_signals`]).
    ///
    /// "CloudFormation doesn't proceed with a stack creation or update until resources
    /// receive the required number of signals or the timeout period is exceeded", and the
    /// cleanup of what a deployment replaced belongs to the phase AFTER its change has gone
    /// through — "the stack update was successful, but CloudFormation is cleaning up the old
    /// resources" — so a replacement still being judged has replaced nothing and the resource
    /// it would replace is left exactly as it is.
    ///
    /// The stack holds them ([`super::StoredStack::hold_superseded_resources`]) until one of
    /// the two things that can become of them happens: the signals RELEASE the deployment and
    /// its cleanup phase takes them down ([`replacement_cleanup`]), or the deployment FAILS
    /// and its rollback finds them exactly where they were, re-declares the configuration
    /// they already have and asks their owning services for nothing
    /// ([`super::StoredStack::reverting`] hands them to it).
    pub superseded: Vec<StoredResource>,
    /// The HOOK INVOCATIONS this deployment made against the stack OPERATION itself, in the
    /// order they were made: two records per invocation, one as the Hook was invoked and one
    /// when it had answered ([`hooks::ran_before_stack`]).
    ///
    /// They are the STACK's own events rather than a resource's — the invocation judged the
    /// operation, not one resource of it — so the operation that drove this walk records them
    /// on the stack ([`super::StoredStack::record_stack_hook_events`]) when it takes the lock
    /// again, exactly as it records the resource transitions beside them.
    pub stack_hooks: Vec<hooks::HookInvocation>,
    /// Every HOOK INVOCATION this deployment made — against the stack operation and against
    /// its resources — as the invocation RESULT record of each
    /// ([`hooks::HookInvocationRecord`]).
    ///
    /// An invocation result is a record of the ACCOUNT and Region rather than of the stack, so
    /// the operation that drove this walk writes them into the store
    /// ([`super::ComAmazonawsCloudformationCloudformationState::record_hook_invocations`]) when
    /// it takes the lock again, which is what `ListHookResults` and `GetHookResult` then
    /// report.
    pub invoked_hooks: Vec<hooks::HookInvocationRecord>,
    /// How many of this walk's resources failed on a NAME CONFLICT CLOUDFORMATION ITSELF
    /// established against a resource that was ALREADY THERE when the operation began — a
    /// physical name another live stack of the account and Region manages
    /// ([`already_managed_reason`]) — when that is what failed EVERY resource this walk
    /// failed.
    ///
    /// Such a finding is the EXISTENCE check's own ([`super::early_validation`]): the
    /// pre-deployment stage leaves a name one of the Region's stacks holds to the deployment
    /// only so the resource's event can name that stack, and the deployment then establishes
    /// exactly what the stage would have. So the operation counts it among its VALIDATION
    /// errors and the stack reports it as the summary over them
    /// ([`Self::validation_failure`]), the way it reports the stage's own.
    ///
    /// `0` where the walk failed no resource, where a resource failed for any other reason
    /// (a refusal the owning service worded about its own namespace, a name this very walk
    /// had just taken — nothing was already there for the stage to have found), or where
    /// CloudFormation refused the deployment before asking anybody.
    pub validation_errors: usize,
}

/// One resource whose creation an owning service accepted and has not finished, or whose
/// deletion it accepted and has not finished.
///
/// What the stack needs in order to go on asking that service about it: which resource it
/// is, which answer ends the wait, and the state that service reported when the call
/// answered.
#[derive(Debug, Clone)]
pub struct Stabilising {
    /// Which of that service's answers ends this wait
    /// ([`super::stabilising::Awaited`]): the resource it created is ready, the resource it
    /// changed is ready, or the resource it deleted is gone — which is also what says which
    /// action a wait that does not come through reports as failed.
    pub awaited: super::stabilising::Awaited,
    pub logical_id: String,
    pub resource_type: String,
    /// The identifier the owning service assigned, which the read that ends the wait
    /// addresses the resource by.
    pub physical_resource_id: String,
    /// That service's own word for the state the resource is in, as its API spells it.
    pub reported_state: String,
    /// The PROVIDER REQUEST this wait is for, where the resource is a CUSTOM RESOURCE
    /// ([`custom_resource`]): such a resource is backed by no API of this emulator's, so
    /// what ends its wait is the answer its provider PUTs to the request's `ResponseURL`
    /// rather than a read of an owning service. `None` for every other resource.
    pub provider_request: Option<custom_resource::ProviderRequest>,
    /// The OPERATION of the owning service whose outcome ends this wait, where the change the
    /// deployment asked for is carried out as an operation of that service's own rather than by
    /// the call that answered: the CodeDeploy DEPLOYMENT moving a Lambda alias whose declaration
    /// hands its traffic shift to CodeDeploy
    /// ([`codedeploy_alias_deployment`]). `None` for every other resource, whose wait is that
    /// service's answer about the resource itself.
    pub awaited_operation: Option<String>,
}

/// What the service that owns a resource says about a resource it has CREATED: whether the
/// resource has reached the state that service reports it ready in.
///
/// Answered by the type's own arm ([`super::provisioner::Provisioner::readiness`]) from
/// that service's own read, so it is never a status this crate guessed. A type whose create
/// leaves the resource ready — which is most of them — answers [`Self::Ready`] without
/// asking anything.
#[derive(Debug, Clone)]
pub(super) enum Readiness {
    /// The resource is in the state that service reports it ready in, so its creation is
    /// finished.
    Ready,
    /// Not yet: the state that service reports the resource in right now.
    Pending(String),
    /// That service reports the resource FAILED: nothing is going to bring it up, so the
    /// resource's creation failed with this reason rather than waiting the window out.
    ///
    /// The reason is the PROVIDER's own sentence about the resource, as that service worded
    /// what it reported — never an envelope: the reporting site is what quotes it in the one
    /// envelope a provider's answer is reported in
    /// ([`handler_reported_failure_reason`]), so an arm that built one here would be
    /// quoted twice.
    Failed(String),
    /// The owning service REFUSED a call the provider made while bringing the resource up — an
    /// association a declared property asks for, which that service takes only once the
    /// resource is available — so the resource's creation failed on that refusal.
    ///
    /// The refusal travels AS the refusal rather than as a sentence, because what is reported
    /// for it is what is reported for a refused create: the message quoted in the provider
    /// envelope, under the `HandlerErrorCode` class THAT code falls in
    /// ([`handler_failure_reason`]) — which only the refusal itself can say.
    Refused(Refusal),
}

/// The `ResourceStatusReason` a readiness answer that FAILED the resource is recorded with.
///
/// The ONE place the two failure answers are turned into a reason, so the create path, the
/// update path and the stabilisation pass cannot word the same failure differently: the
/// provider's own report about the resource is quoted in the provider envelope
/// ([`handler_reported_failure_reason`]), and a call the owning service REFUSED is reported
/// exactly as a refused create is — the same envelope, under the `HandlerErrorCode` class that
/// refusal's own code falls in ([`handler_failure_reason`]).
///
/// `Ready` and `Pending` are no failure and carry no reason; every caller matches them ahead of
/// this, so neither reaches it.
fn provider_failure_reason(
    owner: Option<Owner>,
    physical_resource_id: &str,
    failure: &Readiness,
) -> String {
    match failure {
        Readiness::Failed(reason) => handler_reported_failure_reason(owner, reason),
        Readiness::Refused(refusal) => {
            handler_failure_reason(owner, refusal, physical_resource_id)
        }
        Readiness::Ready | Readiness::Pending(_) => String::new(),
    }
}

/// What the service that owns a resource says about a resource it has been asked to DELETE:
/// whether it still holds the resource.
///
/// Answered by the type's own arm ([`super::provisioner::Provisioner::removal`]) from that
/// service's own read, so it is never a status this crate guessed. A type whose delete takes
/// the resource away — which is most of them — answers [`Self::Gone`] without asking
/// anything.
#[derive(Debug, Clone)]
pub(super) enum Removal {
    /// That service no longer holds the resource, so its deletion is finished.
    Gone,
    /// Not yet: the state that service reports the resource being removed in right now.
    Pending(String),
}

/// What asking the service that OWNS a resource for that resource's configuration
/// established about it — the ACTUAL side of the comparison [`super::drift`] carries out.
///
/// The two ways a read answers with no configuration are different answers, and only one of
/// them says anything about the resource: a read that ANSWERED that the service no longer
/// holds the resource found it gone, while a type no configuration read is served for here
/// was never asked anything at all, so nothing about that resource was established and its
/// configuration is UNCHECKED. Collapsing the two would report a resource its owning service
/// still holds as deleted, and so its stack as drifted, on every check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ActualConfiguration {
    /// The configuration that service reports the resource in now.
    Reported(Value),
    /// That service answered that it no longer holds the resource — judged on its own
    /// not-found code, never on a message.
    Gone,
    /// Nothing was asked of any service: no read of this type's configuration is served
    /// here, so there is nothing to compare the declaration against.
    Unchecked,
}

impl ActualConfiguration {
    /// One owning-service READ as this answer, in the convention every per-type arm answers
    /// in ([`super::provisioner::Provisioner::actual_configuration`]): `None` is that
    /// service answering that it no longer holds the resource.
    pub(super) fn read(reported: Option<Value>) -> Self {
        match reported {
            Some(configuration) => Self::Reported(configuration),
            None => Self::Gone,
        }
    }
}

/// Ask the services that own a Region's still-creating and still-deleting resources whether
/// they are done yet, and record what they answer.
///
/// This is the other half of [`super::stabilising`]: a resource whose owning service
/// accepted the create without reporting the resource ready, or accepted the delete while
/// still holding the resource, holds its stack's operation open, and what ENDS that wait is
/// that service's own answer about the resource — which only a call to it can give. `settle`
/// cannot make that call (it runs under the store lock, and a read of this store cannot reach
/// another service), so the operations that REPORT a stack's progress ask here, before they
/// take the lock: a client polling a stack's resources is exactly the caller that needs the
/// answer.
///
/// What this records was owed at the instant the owning service reached it, whether or not
/// anybody called: the resource became ready, or went away, then, and a wait that has run out
/// ([`super::stabilising::StabilisationBarrier::has_expired`]) failed then. The one thing it
/// changes in another service is what that failure owes: a failed create is rolled back, so
/// the resources it had made are removed again — the same work
/// [`crate::ops::create_stack`]'s own failure path does, and for the same reason
/// [`super::settle_due_rollbacks`] performs a failed update's rollback here rather than under
/// the store lock. Every other call this makes is that service's own READ.
///
/// Only the stacks of the Region the request was signed for are advanced: that is the set
/// the operation calling this reports on, and the Region is what the credential scope of
/// every call made here names.
///
/// The other things an operation in flight can only learn by CALLING another service are
/// driven from here for the same reason: the waits a `AWS::CloudFormation::WaitCondition`
/// holds it at ([`settle_expired_waits`]) and the rollback its `RollbackConfiguration`'s
/// triggers force ([`super::rollback_triggers::settle_triggered_rollbacks`]).
pub async fn advance_stabilisations(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<super::ComAmazonawsCloudformationCloudformationState>,
) {
    let region = super::request_region(ctx.parts());
    advance_stabilisations_in(ctx, state, region.as_str()).await;
}

/// [`advance_stabilisations`] for one named Region, for a caller that has the Region to
/// advance rather than a request signed for it.
///
/// The Region is what every call this makes is scoped to and what selects the stacks to
/// advance, so a caller that is not serving a client's request — the task a landed provider
/// answer starts ([`super::provider_driver`]) — passes the Region the answer was about
/// instead of a context for it to be read off.
pub async fn advance_stabilisations_in(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<super::ComAmazonawsCloudformationCloudformationState>,
    region: &str,
) {
    // WHICH stacks this pass is for: every stack of the Region for a client's own call, and
    // the ONE stack being read for a read THIS service made while provisioning a nested stack
    // — so a hierarchy settles from the bottom up inside one call, without each level asking
    // about every other level ([`progress_probe`]).
    let scope = progress_probe::Scope::of(ctx);
    // How this emulator is reached, kept for the work a provider's answer owes once it lands
    // out of band ([`super::provider_driver`]): the answer arrives at a plane that is not a
    // handler, so the handle a handler has is what that plane publishes the next request
    // through.
    state.lock().remember_provisioning_reach(ctx);
    // The signals the INSTANCES of a signalled resource send, which is what releases a wait
    // whose signals come from them ([`instance_signals`]): read before the waits that have run
    // out are failed, so a gate its instances have signalled is released rather than failed.
    //
    // The pass holds every call it makes in a box of its own, so what this function keeps on
    // the stack for it while the walks below run is the pass's own bookkeeping and not another
    // service's request chain.
    instance_signals::settle_instance_signals(ctx, state, region).await;
    // ...and the BATCHED replacement of an Auto Scaling group's instances an `UpdatePolicy`
    // asks an update for ([`rolling_update`]): read after the signals a batch waits for have
    // been recorded, so a batch its replacements have signalled is through in this pass, and
    // before the waits that have run out are failed.
    rolling_update::settle_rolling_updates(ctx, state, region).await;
    settle_expired_waits(ctx, state, region).await;
    // ...and the rollback the stack's own ROLLBACK TRIGGERS force: an alarm a monitored
    // operation's configuration names, read in CloudWatch before this handler takes the lock,
    // exactly as the waits below are ([`super::rollback_triggers`]).
    super::rollback_triggers::settle_triggered_rollbacks(ctx, state, region).await;
    // Which resources are still waiting, read under a lock of its own: the readiness calls
    // below reach other services' handlers, which take those services' locks, so a client
    // reading THIS service must not be blocked behind them.
    let waiting: Vec<(String, Vec<OpenWait>)> = {
        let store = state.lock();
        store
            .stacks
            .iter()
            .filter(|stack| stack.region == region && scope.covers(stack))
            .filter_map(|stack| {
                let open = stack.open_stabilisations();
                if open.is_empty() {
                    None
                } else {
                    // The properties each resource was DECLARED with travel with its
                    // barrier: the deployment in flight holds them for the resources it is
                    // acting on, and the stack's own records for the ones it already had.
                    // An arm whose readiness depends on what the declaration asked for needs
                    // them, and nothing else about the stack may be read once the lock is
                    // released.
                    let asked = open
                        .into_iter()
                        .map(|barrier| {
                            let declared = declared_properties(stack, &barrier.logical_id);
                            (barrier, declared)
                        })
                        .collect();
                    Some((stack.stack_id.clone(), asked))
                }
            })
            .collect()
    };
    for (stack_id, barriers) in waiting {
        for (barrier, declared) in barriers {
            // A resource whose creation has NOT STARTED is no question for anybody: what it
            // waits for is the resources it depends on, and the pass that creates it once
            // they have answered is [`deferred::resume`].
            if barrier.awaited == super::stabilising::Awaited::Deferred {
                continue;
            }
            // A CUSTOM RESOURCE's wait is no question for an owning service: the resource is
            // backed by the PROVIDER its `ServiceToken` names, and what ends the wait is the
            // answer that provider PUT to the request's `ResponseURL`, which the plane that
            // received it recorded on this barrier
            // ([`crate::service::custom_resource_plane`]). So nothing is asked of anybody
            // for it — the answer is either there or the wait holds.
            let provider_answer = barrier
                .provider_request
                .as_ref()
                .map(|request| (request.request_id.as_str(), barrier.provider_response.as_ref()));
            // WHICH of the owning service's answers ends this wait: that the resource it
            // created is ready, or that the resource it deleted is gone. A removal that is
            // still in flight holds the operation exactly as a creation that is still coming
            // up does, so the two answers are read as the one thing they both are — whether
            // the call that service accepted has been carried out.
            let readiness = match provider_answer {
                Some((_, Some(response))) if response.succeeded() => Ok(Readiness::Ready),
                // The provider says it did not carry the request out, so nothing is going to
                // bring the resource up — or take it away — and what CloudFormation reports
                // is the FAILED response it received from the resource, carrying the message
                // that response stated and the request it answered — or its own diagnostic of
                // a document it would not read
                // ([`custom_resource::ProviderResponse::reported_failure`]).
                Some((request_id, Some(response))) => {
                    Ok(Readiness::Failed(response.reported_failure(request_id)))
                }
                Some((_, None)) => Ok(Readiness::Pending(barrier.reported_state.clone())),
                None => match owner_for(&barrier.resource_type) {
                    Some(provisioner) => match barrier.awaited {
                        // A create's wait and a change's wait ask that service the one
                        // question: is the resource in the state it serves traffic in?
                        super::stabilising::Awaited::Ready
                        | super::stabilising::Awaited::Updated
                        // Unreachable: a wait for a creation that has not started is not
                        // asked of anybody ([`deferred`]) and left this loop above.
                        | super::stabilising::Awaited::Deferred => {
                            // BOXED, like the walk's own provider calls: the read is another
                            // service's whole handler, and this function holds its state while
                            // the passes below it run.
                            Box::pin(provisioner.readiness(
                                ctx,
                                region,
                                &barrier.physical_resource_id,
                                declared.as_ref(),
                                // The OPERATION of the owning service this wait is for, where
                                // the change was carried out as one of its own
                                // ([`super::stabilising::StabilisationBarrier::awaited_operation`]):
                                // the CodeDeploy deployment moving a Lambda alias is the
                                // deployment this pass asks about rather than the alias.
                                barrier.awaited_operation.as_deref(),
                                // Whether what the deployment that OPENED this wait asks for is
                                // the configuration in force before a failed operation, which
                                // is the question [`StackProvenance::putting_back`] answers at
                                // the probe a put-back makes itself. Carried on the barrier,
                                // because the stack moves on while a pass holds a barrier it
                                // read earlier
                                // ([`super::stabilising::StabilisationBarrier::putting_back`]).
                                barrier.putting_back,
                            ))
                            .await
                        }
                        super::stabilising::Awaited::Gone => Box::pin(provisioner.removal(
                            ctx,
                            region,
                            &barrier.physical_resource_id,
                            // The declaration, for the reason the readiness arm above reads
                            // it: a CHILD resource is read back by its parent, which is a
                            // property of the declaration rather than part of the physical id.
                            declared.as_ref(),
                        ))
                        .await
                        .map(|removal| match removal {
                            Removal::Gone => Readiness::Ready,
                            Removal::Pending(state) => Readiness::Pending(state),
                        }),
                    },
                    // Nothing owns the type any more, so there is nothing to ask: the wait is
                    // over, because what opened it was that provisioner's answer.
                    None => Ok(Readiness::Ready),
                },
            };
            let now = SystemTime::now();
            // The identifiers the owning service publishes for a resource that has only NOW
            // come up — an endpoint a still-creating resource did not have — read before the
            // lock is taken, like every other call this module makes. Asked only where that
            // service has just reported the resource ready; a read it refuses leaves the
            // records as they stand, since one unanswered read is no evidence about the
            // resource.
            //
            // For a custom resource those identifiers are the `Data` its provider answered
            // with, which is exactly what `Fn::GetAtt` resolves against for the type: the
            // answer is already in hand, so there is nothing to read.
            //
            // `None` says NOTHING was learnt — the resource is not up yet, or the read was
            // refused — which is not the same as a resource that publishes no value, so the
            // records are left exactly as they stand.
            let ready_attributes: Option<BTreeMap<String, String>> =
                if !matches!(readiness, Ok(Readiness::Ready))
                    || !barrier.awaited.awaits_readiness()
                {
                    None
                } else if let Some((_, Some(response))) = provider_answer {
                    Some(response.data.clone())
                } else {
                    match owner_for(&barrier.resource_type) {
                        Some(provisioner) => Box::pin(provisioner.ready_attributes(
                            ctx,
                            region,
                            &barrier.resource_type,
                            &barrier.physical_resource_id,
                            declared.as_ref(),
                        ))
                        .await
                        .ok(),
                        None => None,
                    }
                };
            // ...and whether that answer is the WHOLE set of values the resource publishes,
            // which decides whether a name it does NOT carry is a name the resource no longer
            // publishes ([`owner::Owner::publishes_every_attribute`]). A custom resource's
            // `Data` is the provider's own answer rather than a read of an owning service, so
            // it is merged as every partial answer is.
            let publishes_every_attribute = provider_answer.is_none()
                && owner_for(&barrier.resource_type)
                    .is_some_and(owner::Owner::publishes_every_attribute);
            // A provider that answered an `Update` with a DIFFERENT `PhysicalResourceId` has
            // REPLACED the resource: the new physical resource is the one the stack keeps,
            // and the OLD one is cleaned up by a further `Delete` carrying the old id and the
            // old properties. That request is sent here, with the lock released, exactly as
            // every other call this module makes is — and it opens a wait of its own, so the
            // operation is not reported complete while the replaced resource is still there.
            //
            // A cleanup the provider's own service REFUSED opens no wait: nothing is going to
            // answer a request that was not delivered. The update itself has already been
            // applied, so what that refusal costs is the removal of the resource the update
            // replaced — reported as that resource's own failed removal (`Err` below), never
            // dropped.
            let mut refused_cleanup: Option<(ReplacedResource, Refusal)> = None;
            let cleanup = match custom_resource_cleanup(&stack_id, &barrier, &readiness) {
                Some(call) => match custom_resource::send(ctx, region, &call.as_provider_call())
                    .await
                {
                    Ok(response_url) => Some(call.awaited_removal(&response_url)),
                    Err(refusal) => {
                        refused_cleanup = Some((call, refusal));
                        None
                    }
                },
                None => None,
            };
            // What a failure the answer makes due owes besides the stack's own failed
            // status: the resources a rolled-back CREATE has to remove again. Taken under
            // the lock and performed with it RELEASED, as every other call this module
            // makes is.
            let unwinding = {
                let mut store = state.lock();
                let Some(stack) = store.resolve_mut(region, &stack_id) else {
                    continue;
                };
                // What the PROVIDER of a custom resource answered is that resource's real
                // identity: the `PhysicalResourceId` it reports is what `Ref` resolves to
                // from here on, whatever identifier the naming rules had computed for the
                // record — and whichever `Status` the answer carried. A provider that could
                // not carry the request out still names the physical resource it is
                // responsible for, and that is the resource CloudFormation then addresses:
                // the `Delete` a rollback sends about it carries the id the provider chose,
                // never one of CloudFormation's own. An answer naming NO physical resource
                // changes nothing ([`super::StoredStack::adopt_provider_identity`]), which
                // is the case of a document this service did not read at all
                // ([`custom_resource::ProviderResponse::too_long`]).
                if barrier.awaited.awaits_readiness() {
                    if let Some(response) = barrier.provider_response.as_ref() {
                        stack.adopt_provider_identity(
                            &barrier.logical_id,
                            &response.physical_resource_id,
                        );
                    }
                }
                let taken = match readiness {
                    Ok(Readiness::Ready) => {
                        if let Some(published) = &ready_attributes {
                            if publishes_every_attribute {
                                stack.adopt_ready_attributes(&barrier.logical_id, published);
                            } else {
                                stack.record_ready_attributes(&barrier.logical_id, published);
                            }
                        }
                        // The cleanup of a replaced resource holds the operation exactly as
                        // the update itself did — recorded BEFORE this wait is released, so
                        // the operation's completion is never made due in between.
                        if let Some(cleanup) = cleanup {
                            stack.record_stabilisations(
                                ::std::slice::from_ref(&cleanup),
                                now,
                            );
                            stack.report_update_cleanup(now);
                        }
                        // ...and a cleanup the provider's service refused is the replaced
                        // resource's own failed removal: the stack records WHICH physical
                        // resource was left behind and why, rather than reporting the update
                        // complete with no trace of it.
                        if let Some((replaced, refusal)) = &refused_cleanup {
                            stack.record_failed_removal(
                                now,
                                &replaced.logical_id,
                                &replaced.resource_type,
                                &replaced.physical_resource_id,
                                &handler_failure_reason(
                                    None,
                                    refusal,
                                    &replaced.physical_resource_id,
                                ),
                            );
                        }
                        stack.release_stabilisation(&barrier, now);
                        None
                    }
                    // Still coming up, or still being removed: the wait holds, unless it has
                    // run out — which is the instant the call the wait was for failed.
                    Ok(Readiness::Pending(state)) => {
                        if barrier.has_expired(now) {
                            stack.fail_stabilisation(
                                now,
                                &barrier,
                                &barrier.not_stabilised_reason(&state),
                            )
                        } else {
                            None
                        }
                    }
                    // That service says the resource will not come up, so waiting the window
                    // out would report a resource as creating that nothing is creating —
                    // whether what it reported is its own account of the resource or a call it
                    // refused while bringing the resource up.
                    Ok(ref failure @ (Readiness::Failed(_) | Readiness::Refused(_))) => stack
                        .fail_stabilisation(
                            now,
                            &barrier,
                            &provider_failure_reason(
                                owner_for(&barrier.resource_type),
                                &barrier.physical_resource_id,
                                failure,
                            ),
                        ),
                    // The service could not be asked at all. One unanswered read is not
                    // evidence about the resource — a service is allowed to throttle or be
                    // briefly unreachable — so the wait holds and the next read asks again;
                    // only the window running out ends it.
                    Err(refusal) => {
                        if barrier.has_expired(now) {
                            stack.fail_stabilisation(
                                now,
                                &barrier,
                                &handler_failure_reason(
                                    owner_for(&barrier.resource_type),
                                    &refusal,
                                    &barrier.physical_resource_id,
                                ),
                            )
                        } else {
                            None
                        }
                    }
                };
                // The records the stack holds are what the rollback takes down and reports
                // ([`unwind`]), read off the stack under the same lock the resources were —
                // with what that rollback does with their `DeletionPolicy`.
                taken.map(|resources| {
                    (
                        resources,
                        stack.held_resource_ids(),
                        dependencies_in_flight(stack),
                        stack.rolled_back_resource_policies(),
                    )
                })
            };
            // The resources the failed create had already made are removed again in the
            // services that own them, exactly as `crate::ops::create_stack`'s own failure
            // path removes them, whichever unwind the create's `OnFailure` opened — and only
            // a delete one of those services REFUSES changes the status that unwind settles
            // into.
            let Some((resources, held, needs, policies)) = unwinding else {
                continue;
            };
            let deleted = unwind(
                ctx,
                region,
                &resources,
                &Teardown {
                    stack_id: &stack_id,
                    held: &held,
                    needs: &needs,
                    on_refusal: OnRefusal::Stop,
                    policies,
                    left_alone: NOTHING_LEFT_ALONE,
                },
            )
            .await;
            let mut store = state.lock();
            let Some(stack) = store.resolve_mut(region, &stack_id) else {
                continue;
            };
            // A resource whose owning service accepted the delete and still holds it holds
            // this rollback open, exactly as the resource that failed to come up held the
            // operation this rollback follows — written down BEFORE the events, so the
            // removal's own terminal event is held back until that service answers.
            stack.record_stabilisations(&deleted.removing, SystemTime::now());
            stack.schedule_resource_events(&deleted.transitions);
            stack.record_materialised_resources(deleted.resources);
            if let Some(failure) = deleted.failure {
                // In the failed status of the unwind in flight, which is the one the create's
                // own `OnFailure` opened ([`super::failed_status_of`]) — and reported once
                // this teardown has asked about every resource it still can.
                let failed_status = super::failed_status_of(&stack.status);
                if !stack.hold_teardown_failure(
                    &deleted.transitions,
                    &deleted.removing,
                    &deleted.refused,
                    failed_status,
                    &failure,
                ) {
                    stack.fail_transition(SystemTime::now(), failed_status, failure);
                }
            }
        }
    }
    // ...and the resources this operation WITHHELD because a resource they read had not
    // published its attributes yet: created now that those waits have answered
    // ([`deferred`]), which is what finishes the walk.
    //
    // BOXED: that pass runs the deployment walk again ([`reconcile`]), which is the deepest
    // work a READ of this service performs, so its whole state is held off this function's
    // own future rather than on the stack of the request that asked.
    Box::pin(deferred::resume(ctx, state, region, &scope)).await;
    // ...and the resources a TEARDOWN in flight left alone because something that depends on
    // them was still being removed: asked about now that those removals have answered
    // ([`outstanding_teardown`]), which is what finishes the teardown.
    //
    // BOXED for the same reason: the pass asks the services that own those resources.
    Box::pin(outstanding_teardown::settle_outstanding_teardowns(
        ctx, state, region,
    ))
    .await;
    // ...and the physical resources a deployment that has now GONE THROUGH superseded: taken
    // down in the cleanup phase that follows the change, which is the phase a replacement
    // held at its own `CreationPolicy` signals only reaches once those signals released it
    // ([`replacement_cleanup`]). After the signals above, so a gate this very pass released
    // is one whose cleanup this same pass carries out.
    //
    // BOXED for the same reason: the pass asks the services that own those resources.
    Box::pin(replacement_cleanup::settle_due_replacement_cleanups(
        ctx, state, region,
    ))
    .await;
    // Last: the notifications the stack events OWE to the stack's `NotificationARNs`. Here
    // for the same reason everything above is — the publish was due the instant the event
    // was recorded, and it reaches another service, which nothing under this store's lock
    // can do ([`super::stack_notifications`]) — and last, so the events this call has just
    // made due are among the ones it publishes.
    super::stack_notifications::deliver(ctx, state, region).await;
    // ...and the status-change events those same stack events owe the account's default
    // EventBridge bus, for the same reason and in the same place: the publication was due the
    // instant the event was recorded, and it reaches another service
    // ([`super::stack_status_events`]).
    super::stack_status_events::deliver(ctx, state, region).await;
    // ...and, where an operation of this Region is STILL in flight once this pass is through,
    // the Region is put back on this service's own clock: a carrier task of its own carries what
    // is left, so the next step of a walk waiting on a span the clock has not run out yet is
    // taken when it falls due rather than at the next read
    // ([`super::stack_progress::carry_region_again`] states what that is for and why re-arming
    // costs nothing). Skipped for a pass made from INSIDE a carrier's own walk — a read this
    // service made while provisioning a nested stack — which names the stack it is reading.
    if !scope.narrowed() {
        super::stack_progress::carry_region_again(ctx, state, region);
    }
}

/// The properties the resource `logical_id` of `stack` was DECLARED with, or `None` where
/// neither the deployment in flight nor the stack's own records hold a record for it.
///
/// The deployment in flight is asked first: its records are the declaration the operation
/// holding the barrier is acting on, while the stack's own records are the declaration in
/// force before it. `None` is "not known here", which is not the same as "declared nothing" —
/// a reader of this holds to whatever the owning service reports instead.
fn declared_properties(stack: &super::StoredStack, logical_id: &str) -> Option<Value> {
    stack
        .pending_deployment
        .as_ref()
        .and_then(|pending| {
            pending
                .resources
                .iter()
                .find(|resource| resource.logical_id == logical_id)
        })
        .map(|resource| resource.properties.clone())
        .or_else(|| {
            stack
                .resources
                .iter()
                .find(|deployed| deployed.resource.logical_id == logical_id)
                .map(|deployed| deployed.resource.properties.clone())
        })
}

/// One resource of a stack whose wait is still open: the barrier that holds it, and the
/// properties its resource was DECLARED with where the records say what they are
/// ([`declared_properties`]).
type OpenWait = (super::stabilising::StabilisationBarrier, Option<Value>);

/// Whether the operation this stack has in flight is PUTTING BACK the configuration in force
/// before a failed update, rather than deploying one a client submitted.
///
/// The rollback of an update is exactly that operation — "if the stack update fails,
/// CloudFormation rolls back the stack to the previous stack configuration" — and its cleanup
/// phase is the same operation finishing, so a wait opened while the stack is in either status
/// is a wait for that previous configuration to be back ([`StackProvenance::putting_back`] is
/// the same reading, made by the pass that performs the revert). The rollback of a failed
/// CREATE is not: it REMOVES what the create made, so there is no earlier configuration of
/// those resources to put back.
///
/// Read where a wait is OPENED ([`super::StoredStack::record_stabilisations`]), so the answer
/// travels with the barrier: the stack moves on while a pass holds a barrier it read earlier,
/// and the question is about the deployment that opened the wait rather than about whatever
/// the stack is doing when a pass gets round to asking.
pub(crate) fn putting_a_configuration_back(stack: &super::StoredStack) -> bool {
    matches!(
        stack.status.as_str(),
        super::status::UPDATE_ROLLBACK_IN_PROGRESS
            | super::status::UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS
    )
}

/// The resource an `Update` a provider answered REPLACED: what the cleanup `Delete` of the
/// old physical resource is sent with.
///
/// Owned rather than borrowed, because it outlives the barrier reading that produced it: the
/// request is sent with the store's lock released.
#[derive(Debug, Clone)]
struct ReplacedResource {
    /// The stack the resource belongs to, which the request names.
    stack_id: String,
    logical_id: String,
    resource_type: String,
    /// The physical resource the provider replaced — the id this `Delete` addresses.
    physical_resource_id: String,
    /// The properties that resource was declared with, which this `Delete` carries: the
    /// `OldResourceProperties` of the `Update` the provider replaced it in answer to.
    properties: Value,
    /// The `RequestId` the cleanup is answered under.
    request_id: String,
}

impl ReplacedResource {
    /// The `Delete` request this cleanup sends.
    fn as_provider_call(&self) -> custom_resource::ProviderCall<'_> {
        custom_resource::ProviderCall {
            request_type: custom_resource::request_type::DELETE,
            request_id: &self.request_id,
            stack_id: &self.stack_id,
            logical_resource_id: &self.logical_id,
            resource_type: &self.resource_type,
            properties: &self.properties,
            physical_resource_id: Some(&self.physical_resource_id),
            old_properties: None,
        }
    }

    /// The wait that cleanup opens: the replaced resource is gone when its provider answers,
    /// at the `ResponseURL` the `Delete` was published under.
    fn awaited_removal(&self, response_url: &str) -> Stabilising {
        Stabilising {
            awaited: super::stabilising::Awaited::Gone,
            logical_id: self.logical_id.clone(),
            resource_type: self.resource_type.clone(),
            physical_resource_id: self.physical_resource_id.clone(),
            reported_state: super::resource_status::DELETE_IN_PROGRESS.to_string(),
            provider_request: Some(self.as_provider_call().remembered(response_url)),
            // What ends this wait is the provider's own answer, not an operation of an owning
            // service ([`Stabilising::awaited_operation`]).
            awaited_operation: None,
        }
    }
}

/// The cleanup `barrier`'s answer owes, or `None` where it owes none.
///
/// "If the custom resource provider returns a new `PhysicalResourceId`, CloudFormation
/// treats the update as a replacement" and sends a `Delete` for the resource that was
/// replaced; the SAME id is an in-place update and owes no `Delete` at all. Every other
/// wait — a create, a delete, a resource of any other type — owes none either.
fn custom_resource_cleanup(
    stack_id: &str,
    barrier: &super::stabilising::StabilisationBarrier,
    readiness: &Result<Readiness, Refusal>,
) -> Option<ReplacedResource> {
    if !matches!(readiness, Ok(Readiness::Ready)) || !barrier.awaited.awaits_readiness() {
        return None;
    }
    let request = barrier.provider_request.as_ref()?;
    if request.request_type != custom_resource::request_type::UPDATE {
        return None;
    }
    let replaced = request.physical_resource_id.as_deref()?;
    let response = barrier.provider_response.as_ref()?;
    if response.physical_resource_id == replaced {
        return None;
    }
    Some(ReplacedResource {
        stack_id: stack_id.to_string(),
        logical_id: barrier.logical_id.clone(),
        resource_type: barrier.resource_type.clone(),
        physical_resource_id: replaced.to_string(),
        // The OLD properties: what the resource that is being cleaned up was declared with,
        // which the `Update` carried as its `OldResourceProperties`.
        properties: request
            .old_properties
            .clone()
            .unwrap_or_else(|| request.properties.clone()),
        request_id: cleanup_request_id(stack_id, barrier, replaced),
    })
}

/// Read the values the service that owns `resource` publishes for it NOW THAT IT IS UP, and
/// merge them into the record the stack keeps.
///
/// Not every `Fn::GetAtt` return value is known when a create is accepted: some are what the
/// owning service fills in as it brings the resource up — the outputs the child of a nested
/// stack publishes, the addresses an instance is assigned, the host a load balancer serves
/// on. The pass that releases a resource's readiness wait reads them for exactly that reason
/// ([`advance_stabilisations_in`]), so a resource that service reports READY AS THE CALL
/// ANSWERS is read the same way: whether a resource was already up when its create answered
/// or came up a moment later is not what decides which of its values a template can read.
///
/// A read that service refuses leaves the record as it stands — one unanswered read is no
/// evidence about the resource — and the merge is the record's own
/// ([`super::StoredResource::publish_attributes`]), shared with the pass above, so the ceiling
/// every resource's attributes are held to lives in one place.
async fn merge_published_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &mut StoredResource,
) {
    let Some(provisioner) = owner_for(&resource.resource_type) else {
        return;
    };
    // BOXED, like every other call this walk makes: the read is another service's whole
    // handler.
    let Ok(published) = Box::pin(provisioner.ready_attributes(
        ctx,
        region,
        &resource.resource_type,
        &resource.physical_resource_id,
        Some(&resource.properties),
    ))
    .await
    else {
        return;
    };
    // Read under the same rule the pass above records by: a provider whose answer is the WHOLE
    // set of values the resource publishes decides which names exist, so that answer REPLACES
    // what the record carried; every other answer fills in what the create could not.
    let _changed = if provisioner.publishes_every_attribute() {
        resource.adopt_published_attributes(&published)
    } else {
        resource.publish_attributes(&published)
    };
}

/// The `RequestId` the cleanup `Delete` of ONE replaced resource is answered under.
///
/// Derived from what identifies that cleanup — the stack, the resource, the physical
/// resource being cleaned up and the request whose answer replaced it — rather than drawn
/// fresh, so two passes that read the same answered barrier build the SAME request: the
/// cleanup is owed once, and a provider that receives it twice is receiving one request
/// twice rather than two cleanups. It is what the wait for that cleanup is identified by
/// ([`super::stabilising::StabilisationBarrier::is_the_same_wait`]), so the stack holds one
/// wait for it however many passes read the answer.
///
/// The form is the 8-4-4-4-12 one every other `RequestId` this service hands out carries
/// ([`custom_resource::new_request_id`] mints a fresh one in the same form).
fn cleanup_request_id(
    stack_id: &str,
    barrier: &super::stabilising::StabilisationBarrier,
    replaced: &str,
) -> String {
    let answered = barrier
        .provider_request
        .as_ref()
        .map(|request| request.request_id.as_str())
        .unwrap_or_default();
    let digits = super::stable_identifier_digits(
        &format!(
            "custom-resource-cleanup|{stack_id}|{logical}|{replaced}|{answered}",
            logical = barrier.logical_id,
        ),
        32,
    );
    format!(
        "{}-{}-{}-{}-{}",
        &digits[0..8],
        &digits[8..12],
        &digits[12..16],
        &digits[16..20],
        &digits[20..32]
    )
}

/// Materialise the failures the WAIT CONDITIONS of this Region's stacks have run out on, and
/// perform the work each one owes the services that own those stacks' resources.
///
/// "If the wait condition doesn't receive the specified number of success signals before the
/// `Timeout` period expires, CloudFormation assumes that the wait condition has failed", and
/// a failed operation is rolled back: a failed CREATE's rollback removes what the create had
/// already made and a failed UPDATE's puts the previous stack configuration back
/// ([`super::wait_conditions::ExpiredWaitOwes`]). Both are CALLS to the services that own
/// those resources, which neither the store's own clock nor a read under its lock can make —
/// so they are made here, by the next operation of this service to be called, exactly as the
/// waits for a resource to come up above are read here.
///
/// What this records was owed at the instant the wait ran out, whether or not anybody called.
async fn settle_expired_waits(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    state: &::engine::ServiceState<super::ComAmazonawsCloudformationCloudformationState>,
    region: &str,
) {
    // The failures the clock has made due, and what each one owes — taken under the lock and
    // performed with it RELEASED, like every other call this module makes.
    let owed: Vec<(String, super::wait_conditions::ExpiredWaitOwes)> = {
        let mut store = state.lock();
        let now = SystemTime::now();
        store
            .stacks
            .iter_mut()
            .filter(|stack| stack.region == region)
            .filter_map(|stack| {
                let owes = stack.fail_expired_wait(now)?;
                Some((stack.stack_id.clone(), owes))
            })
            .collect()
    };
    for (stack_id, owes) in owed {
        // A failed UPDATE's rollback is the one path every rollback this service owes goes
        // through, which the operation calling this drives for itself
        // ([`super::settle_due_rollbacks`]).
        let super::wait_conditions::ExpiredWaitOwes::Removal {
            resources,
            held,
            needs,
            policies,
        } = owes
        else {
            continue;
        };
        // The removal's calls are made exactly as the ones the create's own failure path
        // makes them, and as the waits above are read: through this request's own context.
        let deleted = unwind(
            ctx,
            region,
            &resources,
            &Teardown {
                stack_id: &stack_id,
                held: &held,
                needs: &needs,
                on_refusal: OnRefusal::Stop,
                policies,
                left_alone: NOTHING_LEFT_ALONE,
            },
        )
        .await;
        let mut store = state.lock();
        let Some(stack) = store.resolve_mut(region, &stack_id) else {
            continue;
        };
        // A resource whose owning service accepted the delete and still holds it holds this
        // rollback open: it is not reported complete while a resource it removed is there.
        // Written down BEFORE the events, so the removal's own terminal event is held back
        // until that service answers.
        stack.record_stabilisations(&deleted.removing, SystemTime::now());
        stack.schedule_resource_events(&deleted.transitions);
        stack.record_materialised_resources(deleted.resources);
        if let Some(failure) = deleted.failure {
            // In the failed status of the unwind in flight ([`super::failed_status_of`]), and
            // reported once this teardown has asked about every resource it still can
            // ([`super::StoredStack::hold_teardown_failure`]).
            let failed_status = super::failed_status_of(&stack.status);
            if !stack.hold_teardown_failure(
                &deleted.transitions,
                &deleted.removing,
                &deleted.refused,
                failed_status,
                &failure,
            ) {
                stack.fail_transition(SystemTime::now(), failed_status, failure);
            }
        }
    }
}

/// [`settle_expired_waits`] for a handler that is about to read or write the store: the
/// failures the wait conditions of this Region's stacks have run out on are materialised, and
/// the work each one owes the owning services performed, BEFORE that handler takes the lock.
///
/// Every operation of this service that settles the store calls this first, so the expiry is
/// concluded in ONE place — the one that can make those calls — whichever operation a client
/// happens to call after the wait ran out. Call it with the handler's `ctx` and
/// `&*self.engine`, holding no store lock.
pub async fn settle_expired_wait_failures<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let region = super::request_region(ctx.parts());
    settle_expired_waits(ctx, &state, region.as_str()).await;
}

/// Record, on the transition just planned for `resource`, the NAME-CONFLICT VALIDATION result
/// the collision CLOUDFORMATION ITSELF established is also reported as
/// ([`super::early_validation::name_conflict_of`]).
///
/// The resource's own transition says what happened to the resource and in whose words; this
/// says WHICH validation found the collision, at which element of the template, which is what
/// `DescribeEvents` reports as the operation's `VALIDATION_ERROR` result. Both records belong
/// to one finding, so the result travels with the transition and is appended to the stack's
/// log beside it ([`super::StoredStack::schedule_resource_events`]) — the walk holds no store
/// lock and writes nothing itself.
///
/// A resource whose declaration states no identifier of its own gets none: nothing of its name
/// was asked for, so there is no name-conflict validation to report.
fn record_name_conflict(transitions: &mut [ResourceTransition], resource: &StoredResource) {
    let Some(validation) = super::early_validation::name_conflict_of(resource) else {
        return;
    };
    if let Some(last) = transitions.last_mut() {
        last.name_conflict = Some(validation);
    }
}

/// The error code a provider mints for a declared change the OWNING SERVICE cannot make AT ALL:
/// a property that service fixes when the resource is created — "the value of `logGroupClass`
/// can't be changed after a log group is created" is one — for which it publishes no call that
/// states it on a resource that already exists.
///
/// It is no code any service answers, because nothing was asked of one: the provider refused the
/// change itself. What it says is that the change has no call in EITHER direction, which is what
/// makes the rollback of such an update fail as well
/// ([`Materialised::unappliable_change`]) — as against a refusal the owning service answered,
/// which says only that this one attempt was refused.
pub const CREATE_ONLY_PROPERTY: &str = "CreateOnlyProperty";

/// Record what an owning service already created: the resource exists there with the
/// identity and the configuration it was created with, so the new record carries both
/// rather than the deployment's own idea of them.
///
/// For a resource whose configuration this deployment CHANGES, [`reconcile`] replaces the
/// properties again with the declared ones once the owning service has applied them — so
/// the record still states the configuration the resource really has, never one that was
/// only asked for.
fn carry_forward(existing: &StoredResource, resource: &mut StoredResource) {
    // Whether the resource exists in a service that owns it is what the EXISTING record
    // says: carrying one resource forward cannot make a declared-only resource — one of a
    // type no service here provisions — into a resource some service holds.
    resource.materialised = existing.materialised;
    for (name, value) in &existing.attributes {
        resource.attributes.insert(name.clone(), value.clone());
    }
    // The identifier the resource really has. For a type whose physical id CloudFormation
    // decides, the two are already equal ([`is_same_resource`] compared them); for one its
    // owning service ASSIGNED, this is the only place the minted identifier comes from, so
    // a re-deploy keeps reporting the `j-` job-flow id EMR gave the cluster rather than the
    // name CloudFormation computed for the record.
    resource.physical_resource_id = existing.physical_resource_id.clone();
    // The properties the resource really has are the ones it was created with. For a
    // resource this deployment keeps unchanged they are the same document; where they
    // differ, this is what keeps the stack from recording a configuration nothing applied.
    resource.properties = existing.properties.clone();
}

/// Whether a record of the stack STANDS FOR a resource that can be taken down — the one rule
/// every teardown judges a record by, written once so the walk that CHOOSES what a deployment
/// removes ([`reconcile`]) and the walk that removes it ([`teardown_walk::delete_pass`]) cannot
/// disagree about which records have a disposal to report.
///
/// A record whose create really produced a resource in the service that owns the type does
/// ([`StoredResource::materialised`]). So does a record of a type this emulator provisions
/// NOWHERE: nothing was called for it because there is no API to call — the stack's OWN record
/// IS the resource — and CloudFormation creates, holds and deletes such a resource like any
/// other, reporting each step on the stack's events. What does NOT is a record whose create was
/// REFUSED by the service that owns it: nothing exists anywhere for it, so there is nothing for
/// a later deployment to take down, and the identifier it carries may be another stack's.
pub fn records_a_resource(resource: &StoredResource) -> bool {
    resource.materialised || owner_for(&resource.resource_type).is_none()
}

/// Whether two records are the same resource: the same logical id, of the same type, with
/// the same physical id — the three things that decide whether a deployment keeps a
/// resource or replaces it. The one place that rule is written, so the record a re-deploy
/// carries forward ([`super::StoredStack::deploy_template`]) and the resource
/// [`reconcile`] leaves alone cannot drift apart.
///
/// A resource whose physical id its owning service ASSIGNED is matched by the same rule:
/// the deploying record already carries the id that service minted, because
/// [`super::StoredStack::deploy_template`] carried it forward — nothing here could
/// recompute it. One whose id is an ADDRESS that service REPORTED is matched by what that
/// identifier names rather than by its spelling ([`names_the_same_instance`]), because a
/// deployment recomputes such a value down to the endpoint it was reported at.
///
/// For a type whose resource lives INSIDE a parent, the physical name identifies one resource
/// only together with that parent ([`super::physical_name::scope_of`], which is the scope the
/// owning service addresses one of its resources in), so two records carrying one name under
/// DIFFERENT parents are two resources: a declaration that moves such a resource to another
/// parent asks for one the resource that exists cannot become, which is a resource this
/// deployment creates rather than a name it asks that service to re-point.
pub fn is_same_resource(left: &StoredResource, right: &StoredResource) -> bool {
    left.logical_id == right.logical_id
        && left.resource_type == right.resource_type
        && names_the_same_instance(
            &left.resource_type,
            &left.physical_resource_id,
            &right.physical_resource_id,
        )
        && super::physical_name::scope_of(left) == super::physical_name::scope_of(right)
}

/// Whether two physical identifiers of a resource of `resource_type` name the SAME instance.
///
/// Identical values do, which is the whole answer for every type whose identifier is a name, an
/// id or an ARN. For a type whose identifier is an ADDRESS of the endpoint this emulator is
/// served at ([`super::template::identity_is_a_reported_address`]), two DIFFERENT values can
/// name one resource as well: a queue url names its queue by its `/<accountId>/<QueueName>`
/// path, its authority naming the endpoint the url was reported at, and "which authority a url
/// carries decides nothing about WHICH queue it addresses" — that is the reading Amazon SQS
/// itself resolves a `QueueUrl` by. So the value the naming rules computed against that
/// service's published regional host and the one it ANSWERED with at this emulator's own
/// endpoint are one identifier, while two different paths are two queues: a declaration whose
/// name — generated or stated — resolves to another path still asks for a resource the one
/// that exists cannot become.
fn names_the_same_instance(resource_type: &str, left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    if !super::template::identity_is_a_reported_address(resource_type) {
        return false;
    }
    // The path of an address: what follows the authority, which is what names the resource.
    // A value carrying no path at all names nothing to compare.
    let path = |value: &str| {
        let after_scheme = ::service_common::data_plane_addressing::url_authority(value);
        after_scheme
            .find('/')
            .map(|at| after_scheme[at..].trim_end_matches('/').to_string())
            .filter(|path| path.len() > 1)
    };
    match (path(left), path(right)) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

/// Whether the record `existing` is the resource `declared` ASKS FOR: the same identity
/// ([`is_same_resource`]), and a declaration that still asks for the resource that identity
/// names — one stating every property the resource cannot take a new value for alike
/// ([`super::stack::declares_the_same_replacing_properties`], read here rather than asked
/// again, so the deployment and the rename pass cannot disagree about what a replacement is).
///
/// The identity alone does not settle it, because an identifier can stand still while the
/// declaration asks for something the resource cannot become. An Amazon ECS task-definition
/// revision is one such resource: it is immutable, every property of the type carries "Update
/// requires: `Replacement`" ([`super::template::replacement_properties`]), and its ARN is its
/// family and a number — nothing of the properties it was created with. So is any resource
/// whose name its own DECLARATION states: CloudFormation generates the name of a resource it
/// may have to replace and gives the replacement a fresh one
/// ([`super::replacing_update::rename_replacements`], which moves the identifier with it),
/// while a template that states the name leaves the identifier where it is however the rest of
/// the declaration changes. Either way the declaration asks for a resource the one that exists
/// cannot become, which this deployment CREATES — and the create is what the service that owns
/// the type then answers, whether by making the resource or by refusing the identity as one it
/// already holds.
fn is_the_declared_resource(existing: &StoredResource, declared: &StoredResource) -> bool {
    is_same_resource(existing, declared)
        && super::stack::declares_the_same_replacing_properties(existing, declared)
}

/// Whether a record of the set a deployment reconciles against is a resource the stack has
/// ALREADY DEPLOYED, so a deployment that re-declares it with the same identity
/// ([`is_same_resource`]) acts on nothing.
///
/// A deployment creates a resource the stack does not have yet, and that is what a RECORD
/// says: one the owning service created carries `materialised`, and one of a type no service
/// here provisions carries no flag because there was never anything to create — the stack
/// still recorded it as a resource it created, under the identifier the naming rules
/// computed, and the next deployment of the same declaration must not report it as created
/// all over again. What the flag separates is therefore the DECLARED-ONLY record (nothing to
/// create, nothing to carry out) from one whose create an owning service refused or never
/// reached: that resource does not exist there, so a deployment that declares it again
/// creates it.
///
/// Which types are declared-only is asked of [`owner_for`] — the one seam that answers who
/// provisions a type, whichever module that type's arms live in. Asking a sub-catalogue of it
/// instead would read a type it does not list as declared-only, and a refused create of such
/// a type would then be taken for a resource that exists: the next deployment would ask its
/// owning service to CHANGE a resource that service does not hold.
pub(super) fn already_deployed(existing: &StoredResource) -> bool {
    existing.materialised || owner_for(&existing.resource_type).is_none()
}

/// What deleting a stack's resources left.
#[derive(Debug, Clone, Default)]
pub struct Deleted {
    /// The stack's resources as the deletion left them: one whose deletion the owning
    /// service carried out no longer carries `materialised`, so a retried delete does not
    /// ask for it again.
    pub resources: Vec<StoredResource>,
    /// The reason the stack's deletion cannot be reported as complete: an owning service
    /// refused to delete one of the resources — the stack-level summary of which ones
    /// ([`super::resource_failure_summary`]), with that service's own refusal carried on
    /// the resource's transition.
    pub failure: Option<String>,
    /// Every resource transition this deletion made, oldest first — the stack's
    /// per-resource event records, exactly as [`Materialised::transitions`] carries a
    /// deployment's.
    pub transitions: Vec<ResourceTransition>,
    /// The resources whose deletion the owning service ACCEPTED while still holding them:
    /// the call went through and the resource is not gone yet, so the operation that deleted
    /// it is held open until that service no longer holds it
    /// ([`super::stabilising`]) — a stack operation is never reported complete while a
    /// resource it deleted is still there. Recorded by the operation that drove the teardown
    /// ([`super::StoredStack::record_stabilisations`]), exactly as
    /// [`Materialised::stabilising`] is.
    pub removing: Vec<Stabilising>,
    /// The resources the owning service REFUSED to delete, in the order this walk reached
    /// them: the logical ids [`Deleted::failure`] summarises.
    ///
    /// What a FURTHER pass of the same teardown must leave alone ([`Teardown::left_alone`]):
    /// the refusal has already been reported on each of them, so a pass that asks about the
    /// resources an unfinished removal held back asks about none of these a second time.
    pub refused: Vec<String>,
    /// The refused resources whose refusal a teardown RE-ASKS ([`re_asked_delete`]): something
    /// ELSE still holds them and that holder can itself be on its way out, or the owning
    /// service is still finishing an operation on the resource and finishes it on its own
    /// clock.
    pub re_askable: Vec<String>,
}

/// The error codes an owning service answers a delete with when something ELSE still holds the
/// resource — as against a refusal about the resource's OWN state, which says nothing about
/// another resource going away.
///
/// "If you attempt to delete a security group that is associated with an instance or network
/// interface, is referenced by another security group in the same VPC, or has a VPC
/// association, the operation fails with `DependencyViolation`" (`DeleteSecurityGroup`), and
/// the same code answers the subnet an instance is still in and the VPC a subnet is still in
/// (`DeleteSubnet`, `DeleteVpc`): one code, for one meaning. A service that words that class
/// with another code belongs in this list beside it — which is why the list is not EC2's code
/// alone:
///
/// * `ConflictException` (HTTP 409) is how Amazon API Gateway words it. `DeleteAuthorizer`
///   answers it while a `Method` of the api still names the authorizer in its `authorizerId`,
///   and the same code refuses a deployment a stage still serves and a model a method still
///   names. The holder is a CHILD of the api — a method lives on a `Resource`, which is a
///   stack resource of its own whose delete takes its methods with it — so it can be on its
///   way out of the same teardown.
/// * `DeleteConflict` (HTTP 409) is how Identity and Access Management words it: "the request
///   was rejected because it attempted to delete a resource that has attached subordinate
///   entities" (`DeleteConflictException`), which is what a role that still holds a policy, an
///   instance profile that still holds a role and a group that still holds a user answer.
/// * The `ClusterContains…` family is how Amazon ECS words it, one code per kind of holder:
///   "you can't delete a cluster that has active tasks" (`ClusterContainsTasksException`),
///   "you can't delete a cluster that has registered container instances"
///   (`ClusterContainsContainerInstancesException`), "you can't delete a cluster that contains
///   services" (`ClusterContainsServicesException`) and a cluster that "still has active
///   capacity providers" (`ClusterContainsCapacityProviderException`). Every holder those name
///   is itself a resource that can be on its way out of the same teardown — the Auto Scaling
///   group whose machines are the cluster's container instances, the tasks those machines run,
///   the service that placed them, the capacity provider over that group — so the cluster is
///   let go of once they are gone.
///
/// Each of those is about something ELSE holding the resource, which is one of the two classes
/// a teardown re-asks ([`re_asked_delete`]); a refusal about the resource's OWN state keeps its
/// own code and is reported as it stands unless that state is one the owning service is itself
/// leaving ([`BUSY_FINISHING_ITS_OWN_OPERATION`]).
pub const HELD_BY_ANOTHER_RESOURCE: &[&str] = &[
    "DependencyViolation",
    "ConflictException",
    "DeleteConflict",
    "ClusterContainsTasksException",
    "ClusterContainsContainerInstancesException",
    "ClusterContainsServicesException",
    "ClusterContainsCapacityProviderException",
];

/// The error codes an owning service answers a delete with while it is still FINISHING an
/// operation on THAT resource — a transient state it leaves on its own clock, as against a
/// state only another call could leave.
///
/// Such a refusal names no verdict about the delete: the resource is simply not accepting a
/// mutation at this instant, and the service says so and says to wait — "the specified cluster
/// is in a busy state. Cluster attachments must be in UPDATE_COMPLETE or UPDATE_FAILED state
/// before they can be updated. Wait and try again." is how Amazon ECS words it
/// (`UpdateInProgressException`, which `PutClusterCapacityProviders`, `DeleteCluster`,
/// `DeleteCapacityProvider` and `UpdateClusterSettings` all model), and a cluster whose
/// capacity-provider configuration a client changed moments before the stack came down is in
/// exactly that state. So the delete is asked AGAIN until the service has finished, for the
/// same reason a delete refused because another resource still holds it is: `DELETE_FAILED` is
/// the status of a resource the owning service would not delete, not of one it had not got
/// round to yet.
pub const BUSY_FINISHING_ITS_OWN_OPERATION: &[&str] = &["UpdateInProgressException"];

/// Whether a delete an owning service refused with `code` is one a teardown ASKS AGAIN: the two
/// classes above, and nothing else.
///
/// The ONE reading of that question, so the walk that classifies a refusal
/// ([`teardown_walk::delete_pass`]) and the re-ask that acts on it cannot drift.
#[must_use]
pub fn re_asked_delete(code: &str) -> bool {
    HELD_BY_ANOTHER_RESOURCE.contains(&code) || BUSY_FINISHING_ITS_OWN_OPERATION.contains(&code)
}

/// What a teardown does with a resource the service that owns it REFUSES to delete.
///
/// `DeleteStackInput$DeletionMode` is what chooses: "STANDARD — use the standard behavior",
/// under which the refusal is the stack's failure, and "FORCE_DELETE_STACK — delete the stack
/// if it's stuck in a DELETE_FAILED state due to resource deletion failure", under which the
/// refused resource is left where it is and the stack's deletion goes on without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnRefusal {
    /// The refusal STOPS the teardown and is the stack's own failure: nothing after the
    /// refused resource is asked about ([`Deleted::failure`] names it).
    Stop,
    /// The refused resource is ABANDONED — nothing more is asked of its owning service, so
    /// it stays exactly as it is — and the walk carries on with the rest, so the teardown
    /// reports no failure of its own.
    Abandon,
    /// The refusal is REPORTED on the resource (`DELETE_FAILED`, carrying why) and is not the
    /// teardown's failure: the resource is left where it is, the stack stops recording it, and
    /// the walk carries on with the rest.
    ///
    /// This is the CLEANUP of a resource an update REPLACED, which runs after the replacement
    /// is already in force: "UPDATE_COMPLETE_CLEANUP_IN_PROGRESS — the stack update was
    /// successful, but CloudFormation is cleaning up the old resources" (the stack status of
    /// that phase), so the change the update made cannot be undone by a delete that failed
    /// afterwards — the old physical resource is simply left behind, no longer held by the
    /// stack.
    Orphan,
}

/// Delete the resources a stack created, newest first — the reverse of the order they were
/// created in, so a resource is deleted before whatever it depends on.
///
/// [`Deleted::failure`] names the first resource whose owning service refused to delete
/// it; the stack's deletion cannot be reported as complete then, and the resources it had
/// already deleted are reported as deleted so a retry does not ask for them again. A
/// resource the service no longer has is a success: the request asks for a state the
/// service is already in. Under [`OnRefusal::Abandon`] a refusal is not a failure at all:
/// that resource is left alone and the walk goes on, so the teardown answers no failure and
/// the stack's deletion completes around what could not be deleted.
///
/// `held` is the logical ids the stack HOLDS a record of
/// ([`super::StoredStack::held_resource_ids`]) — the resources this teardown is responsible
/// for. Every one of them goes through its deletion and is recorded as the pair of
/// transitions it went through ([`Deleted::transitions`]), which is what names the resource
/// a deletion failed on and what makes the teardown's order observable: a resource of a type
/// this emulator provisions NOWHERE has no owning service to ask, so nothing is asked of
/// anybody, but the stack owned the record and its removal is reported exactly as any other
/// resource's is. A record the stack does NOT hold — one whose create an owning service
/// refused, one a failed deployment never reached — has nothing to remove and is recorded
/// nowhere.
///
/// What becomes of each PHYSICAL resource is its own `DeletionPolicy`, where this walk is one
/// that reads the attribute ([`Policies`]): `Retain` is asked of nobody and recorded
/// `DELETE_SKIPPED`, `Snapshot` is the owning service's delete taking a final snapshot
/// ([`final_snapshot_identifier`]), and `Delete` — the default, and what a walk that does not
/// read the attribute does — is the delete this walk has always made.
///
/// A resource whose owning service ACCEPTED the delete without having removed the resource
/// yet is reported in [`Deleted::removing`]: the operation that drove this teardown holds its
/// completion on those, so no stack operation is reported complete while a resource it
/// deleted is still there.
///
/// A resource an owning service REFUSES because something that is ITSELF being released still
/// holds it ([`HELD_BY_ANOTHER_RESOURCE`]), or because the service is still finishing an
/// operation on that very resource ([`BUSY_FINISHING_ITS_OWN_OPERATION`]), is asked about
/// again, up to [`DELETE_ATTEMPTS`] times: a deletion waits for a release or an update in
/// flight instead of reporting a resource it could have deleted as one it could not. Any other
/// refusal about the resource's OWN state is reported as it is.
pub async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resources: &[StoredResource],
    walk: &Teardown<'_>,
) -> Deleted {
    teardown_walk::reattempted(
        ctx,
        region,
        resources,
        walk,
        DELETE_ATTEMPTS,
        teardown_walk::Reask::WhileTheServiceHasNotLetGo,
    )
    .await
}

/// How many times a teardown whose own FAILURE ends the stack operation asks the owning
/// services whether the removals it had already accepted have been carried out.
///
/// A refusal CONCLUDES the operation — the stack takes its failed status on the spot — and
/// the waits a teardown leaves behind ([`Deleted::removing`]) are released by an operation
/// that is still in flight, which a concluded one is not. So a walk that is about to report a
/// failure asks those services itself. The bound is generous, for the reason
/// [`UNWIND_ATTEMPTS`] is: together with [`ACCEPTED_REMOVAL_RETRY_DELAY`] it has to outlast
/// the spans the services of this emulator take to carry a removal out, or a resource one of
/// them was about to let go of would be reported as one it still holds.
const ACCEPTED_REMOVAL_ATTEMPTS: usize = 40;

/// How long that wait leaves between asks. Chosen: short enough that the removals a teardown
/// accepted are noticed as soon as they land, rather than one span after.
const ACCEPTED_REMOVAL_RETRY_DELAY: ::std::time::Duration =
    ::std::time::Duration::from_millis(100);

/// Carry out the removals a teardown that FAILED had already accepted, before the failure it
/// is about to report concludes the operation.
///
/// CloudFormation reports a resource `DELETE_COMPLETE` only once the service that owns it no
/// longer holds it, and it does not report an operation finished — completed or failed —
/// while a resource it deleted is still there. A teardown that goes through holds to that
/// through the waits it leaves behind ([`Deleted::removing`], released by
/// [`outstanding_teardown`] as the operation goes on); one whose own refusal ends the
/// operation has no such later pass, so the answers are read here, from the owning services'
/// own reads ([`super::provisioner::Provisioner::removal`]) and never a span this crate
/// assumed. Every resource reported gone loses its wait: the stack's failure then reports a
/// deletion that really happened.
///
/// Nothing is waited for where the walk has no failure to report, where it accepted no
/// removal, or where the only waits left are a CUSTOM RESOURCE's — what ends one of those is
/// the answer its provider PUTs to the request, which no read of this crate's can bring
/// forward. A removal an owning service has not carried out inside the bound keeps its wait,
/// exactly as it would without this pass.
async fn settle_accepted_removals(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    outcome: &mut Deleted,
) {
    if outcome.failure.is_none() {
        return;
    }
    for attempt in 0..ACCEPTED_REMOVAL_ATTEMPTS {
        if !outcome.removing.iter().any(answered_by_a_read) {
            return;
        }
        if attempt > 0 {
            ::tokio::time::sleep(ACCEPTED_REMOVAL_RETRY_DELAY).await;
        }
        let mut still_removing: Vec<Stabilising> = Vec::new();
        for pending in ::std::mem::take(&mut outcome.removing) {
            if !answered_by_a_read(&pending) {
                still_removing.push(pending);
                continue;
            }
            let gone = match owner_for(&pending.resource_type) {
                // BOXED, for the reason the walk's own calls are: the read is the owning
                // service's whole handler.
                Some(provisioner) => matches!(
                    Box::pin(provisioner.removal(
                        ctx,
                        region,
                        &pending.physical_resource_id,
                        // The declaration the stack holds for the resource, which is what a
                        // CHILD resource is read back by its parent from: the walk's own
                        // records are what this pass is settling.
                        outcome
                            .resources
                            .iter()
                            .find(|resource| resource.logical_id == pending.logical_id)
                            .map(|resource| &resource.properties),
                    ))
                    .await,
                    Ok(Removal::Gone)
                ),
                // No service of this emulator owns the type, so no read will ever answer
                // for it: there is nothing left holding the resource and nothing to wait
                // for.
                None => true,
            };
            if !gone {
                still_removing.push(pending);
            }
        }
        outcome.removing = still_removing;
    }
}

/// Whether what ends this wait is a READ of the service that owns the resource — which is
/// every resource but a CUSTOM RESOURCE, whose wait is the answer its own provider owes the
/// request it was sent ([`custom_resource`]).
fn answered_by_a_read(pending: &Stabilising) -> bool {
    pending.awaited == super::stabilising::Awaited::Gone && pending.provider_request.is_none()
}

/// What one teardown walk is judged by, beside the resources it is walking: the records the
/// stack HOLDS, what each of them needs, what a refusal does, and whether the walk reads each
/// resource's own `DeletionPolicy`.
///
/// One value rather than four arguments, because every caller of [`delete`], [`unwind`] and
/// the passes behind them answers all four for the same walk.
#[derive(Debug, Clone, Copy)]
pub struct Teardown<'a> {
    /// `Stack$StackId`: the stack whose resources this teardown is taking down, which is
    /// what a CUSTOM RESOURCE's `Delete` request names ([`custom_resource::ProviderCall`]).
    pub stack_id: &'a str,
    /// The logical ids the stack holds a record of
    /// ([`super::StoredStack::held_resource_ids`]) — the resources this teardown is
    /// responsible for.
    pub held: &'a BTreeSet<String>,
    /// What each of those resources needs ([`Dependencies`]).
    pub needs: &'a Dependencies,
    /// What the walk does with a resource the owning service refuses to delete.
    pub on_refusal: OnRefusal,
    /// Whether the walk reads each resource's own `DeletionPolicy` ([`Policies`]).
    pub policies: Policies,
    /// The resources this walk LEAVES ALONE whatever it finds: the ones an earlier pass of
    /// the same teardown was refused ([`Deleted::refused`]) and everything those need
    /// ([`needed_by`]).
    ///
    /// A refusal has been reported on each of them already, and a resource a refused one
    /// needs cannot be deleted while that one is still there — so a pass that is only there
    /// to ask about the resources an unfinished removal held back asks about none of them,
    /// and reports no second refusal of its own. [`NOTHING_LEFT_ALONE`] for the first pass of
    /// a teardown, which has been refused nothing yet.
    pub left_alone: &'a BTreeSet<String>,
}

/// The [`Teardown::left_alone`] of a walk no earlier pass of the same teardown was refused
/// anything by — every walk but the owed pass that follows a held refusal.
pub const NOTHING_LEFT_ALONE: &BTreeSet<String> = &BTreeSet::new();

/// The DIRECT dependency relation of the resources a teardown is walking, keyed by logical
/// id: what each resource needs ([`super::StoredStack::resource_dependencies`]).
///
/// A deletion asks the owning services in reverse creation order — a resource before
/// whatever it depends on — and the relation is what says WHICH resources a refusal holds
/// back: a resource the refused one needs cannot be deleted while that one is still there, so
/// the walk leaves it alone and the stack keeps its record. An EMPTY relation is one the
/// caller does not know (a deployment taking down what it replaced knows the template it is
/// deploying, not the stack's), and then a refusal holds nothing else back.
pub type Dependencies = BTreeMap<String, BTreeSet<String>>;

/// The `Properties` each resource of the template being deployed DECLARES, keyed by logical id:
/// the document as the TEMPLATE wrote it, with every intrinsic function still unevaluated.
///
/// The resolved document the walk carries says nothing about WHERE each of its values came
/// from, and that is what a re-pointing has to know ([`StackProvenance::declarations`]).
pub type Declarations = BTreeMap<String, Value>;

/// The declarations the operation IN FLIGHT on `stack` is deploying ([`Declarations`]), or an
/// EMPTY set for a deployment that deploys the stack's RECORDS rather than a template.
///
/// Read beside the dependency relation above and under the same lock, so the declarations and
/// the records the walk is given are one reading of the stack.
pub fn declarations_in_flight(stack: &super::StoredStack) -> Declarations {
    match stack.pending_deployment.as_ref() {
        Some(deployment) => deployment.declarations.clone(),
        None => Declarations::new(),
    }
}

/// The Lambda aliases of the operation IN FLIGHT on `stack` whose traffic shift its template
/// hands to CodeDeploy ([`StackProvenance::alias_updates`]), or an EMPTY set for a deployment
/// that deploys the stack's RECORDS rather than a template.
///
/// Read beside the declarations above and under the same lock, for the same reason.
pub fn alias_updates_in_flight(
    stack: &super::StoredStack,
) -> Vec<super::codedeploy_alias_update::DeclaredAliasUpdate> {
    match stack.pending_deployment.as_ref() {
        Some(deployment) => deployment.alias_updates.clone(),
        None => Vec::new(),
    }
}

/// The Auto Scaling groups of the operation IN FLIGHT on `stack` whose `UpdatePolicy` states
/// what the update of the group does about its instances ([`StackProvenance::group_updates`]),
/// or an EMPTY set for a deployment that deploys the stack's RECORDS rather than a template.
///
/// Read beside the alias updates above and under the same lock, for the same reason.
pub fn group_updates_in_flight(
    stack: &super::StoredStack,
) -> Vec<super::group_update_policy::DeclaredGroupUpdate> {
    match stack.pending_deployment.as_ref() {
        Some(deployment) => deployment.group_updates.clone(),
        // A deployment that deploys the stack's RECORDS holds no declaration to read a policy
        // off, and a record carries no resource attribute — so what governs it is the policy of
        // the revision IN FORCE, which a rolled-back update has put back with the rest of the
        // stack's configuration ([`super::StoredStack::group_update_policies`]). That is the
        // policy the group's put-back is carried out under: the one the revision being put back
        // declared, never the one the failed update submitted.
        None => stack.group_update_policies.clone(),
    }
}

/// The dependency relation the teardown of the operation IN FLIGHT on `stack` is judged
/// against ([`Dependencies`]): the one of the template that operation is deploying where it
/// has one — a failed CREATE's rollback takes down what that create was deploying — and the
/// one in force on the stack otherwise, which is what its own deletion walks.
///
/// Read under the same lock the resources are, by the operation that is about to drive the
/// teardown, so the relation and the records it is asked about are one reading of the stack.
pub fn dependencies_in_flight(stack: &super::StoredStack) -> Dependencies {
    match stack.pending_deployment.as_ref() {
        Some(deployment) => deployment.dependencies.clone(),
        None => stack.resource_dependencies.clone(),
    }
}

/// Every resource `refused` needs, directly or through another resource — the set a teardown
/// that could not delete `refused` must leave alone.
///
/// Walked breadth-first over the relation, visiting each logical id at most once, so a
/// relation with a cycle in it (which no deployable template has) terminates.
fn needed_by(needs: &Dependencies, refused: &str) -> BTreeSet<String> {
    let mut closure: BTreeSet<String> = BTreeSet::new();
    let mut frontier: Vec<&str> = vec![refused];
    while let Some(logical_id) = frontier.pop() {
        let Some(needed) = needs.get(logical_id) else {
            continue;
        };
        for dependency in needed {
            if closure.insert(dependency.clone()) {
                frontier.push(dependency.as_str());
            }
        }
    }
    closure
}

/// Whether `logical_id` depends — directly or through another resource — on one of
/// `unpublished`: the resources whose own attributes are not published yet.
///
/// What a resource DEPENDS ON is what its declaration reads ([`Dependencies`]), so this is
/// the one question that decides whether its declaration is resolved: a resource none of
/// whose dependencies is waiting reads nothing that is still unknown. An EMPTY set is
/// nothing waiting, which is the common case and answers without walking the relation.
fn awaits_a_dependency(
    logical_id: &str,
    dependencies: &Dependencies,
    unpublished: &BTreeSet<String>,
) -> bool {
    if unpublished.is_empty() {
        return false;
    }
    needed_by(dependencies, logical_id)
        .iter()
        .any(|needed| unpublished.contains(needed))
}

/// Whether `logical_id` depends — directly or through another resource — on one of the
/// resources this walk could not carry out ([`reconcile`]'s own `failed`).
///
/// Judged by the same relation [`awaits_a_dependency`] reads, for the same reason: what a
/// resource depends on is what its declaration reads, and a declaration reading a resource
/// that failed is not one any owning service could be asked for. Such a resource is left
/// alone — nothing is attempted for it and it reports no transition of its own — while every
/// resource whose dependencies DID come through is still attempted, which is what makes a
/// failed deployment report every broken resource rather than the first one.
fn depends_on_a_failure(
    logical_id: &str,
    dependencies: &Dependencies,
    failed: &[(String, &'static str)],
) -> bool {
    if failed.is_empty() {
        return false;
    }
    needed_by(dependencies, logical_id)
        .iter()
        .any(|needed| failed.iter().any(|(id, _)| id == needed))
}

/// Whether a teardown reads each resource's own `DeletionPolicy`
/// ([`super::deletion_policy`]) for what becomes of the physical resource.
///
/// The attribute says what to do with a resource "when its stack is deleted", and
/// CloudFormation reads it wherever the stack STOPS MANAGING the resource: the stack's own
/// deletion, and a deployment that no longer declares it. The OLD physical resource of a
/// REPLACEMENT is a different event governed by a different attribute —
/// `UpdateReplacePolicy`, whose action this service reports
/// ([`super::change_plan::policy_action`]) — so a walk taking one of those down reads THAT
/// attribute instead ([`Policies::Replaced`]), whose three documented values are the first
/// three of these and whose documented default is to delete the resource.
///
/// WHICH walk this is also answers the one value whose meaning depends on the walk,
/// `RetainExceptOnCreate` ([`policy_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policies {
    /// Each resource's own `DeletionPolicy` decides what becomes of it.
    Honoured,
    /// Each resource's own `DeletionPolicy` decides what becomes of it, and this walk is the
    /// ROLLBACK of the operation that CREATED the resources it is taking down — the one
    /// event `RetainExceptOnCreate` does not keep a resource at
    /// ([`super::deletion_policy::RETAIN_EXCEPT_ON_CREATE`]).
    RolledBack,
    /// Each resource's own `UpdateReplacePolicy` decides what becomes of it: this walk is
    /// taking down the old physical resource of a replacement.
    Replaced,
    /// The physical resource is deleted whatever either attribute states.
    Ignored,
}

/// What this walk does with one resource: the attribute the walk reads for it, and the
/// documented default otherwise ([`super::deletion_policy::default_for`]) — which is also what
/// a declaration naming a value that is none of the documented ones gets.
///
/// `RetainExceptOnCreate` is `DeletionPolicy`'s fourth value, and the one whose answer depends
/// on the walk: "retain the resource only if the resource creation fails", so it keeps the
/// resource exactly as `Retain` keeps one wherever the stack STOPS MANAGING a resource it has
/// — the stack's own deletion, and a deployment that no longer declares it — and the resource
/// is deleted only where the walk is the rollback of the operation that created it
/// ([`Policies::RolledBack`]). `UpdateReplacePolicy` documents three values and not that one,
/// so a declaration stating it THERE states no documented policy and gets the default: the
/// old resource of a replacement is not one whose creation failed.
fn policy_of(resource: &StoredResource, policies: Policies) -> &str {
    let stated = match policies {
        Policies::Ignored => return super::deletion_policy::DELETE,
        Policies::Replaced => {
            return resource
                .update_replace_policy
                .as_deref()
                .unwrap_or(super::deletion_policy::DELETE)
        }
        Policies::Honoured | Policies::RolledBack => resource.deletion_policy.as_deref(),
    };
    match stated.unwrap_or_else(|| {
        super::deletion_policy::default_for(&resource.resource_type, &resource.properties)
    }) {
        super::deletion_policy::RETAIN_EXCEPT_ON_CREATE => match policies {
            Policies::RolledBack => super::deletion_policy::DELETE,
            _ => super::deletion_policy::RETAIN,
        },
        documented => documented,
    }
}

/// How many digest characters the identifier of a `Snapshot` policy's snapshot ends in.
///
/// Enough that the name cannot be one a caller happened to create a snapshot of its own
/// under, and short enough to leave the resource's own identifier legible inside the length
/// every owning service's final-snapshot member bounds (Amazon RDS's
/// `FinalDBSnapshotIdentifier` admits 255 characters).
const FINAL_SNAPSHOT_DIGEST_CHARS: usize = 8;

/// What the digest of a final snapshot's identifier is derived under, which keeps it apart
/// from every other identifier this crate derives from the same resource.
const FINAL_SNAPSHOT_SALT: &str = "final-snapshot";

/// The identifier CloudFormation asks the owning service to take the snapshot of a
/// `Snapshot` policy's resource under.
///
/// Derived from the resource's own physical id, so the snapshot a deletion leaves behind
/// names the resource whose contents it holds, and a deletion ASKED AGAIN (a stack whose
/// earlier deletion failed on another resource) asks for that same snapshot rather than a
/// second one. The form is the one those services' final-snapshot members admit — the
/// resource's identifier, which is one of their own identifiers already, and hexadecimal
/// digits after a single hyphen.
fn final_snapshot_identifier(resource: &StoredResource) -> String {
    format!(
        "{}-{}",
        resource.physical_resource_id.trim_end_matches('-'),
        super::template::content_digest(
            FINAL_SNAPSHOT_SALT,
            &resource.physical_resource_id,
            FINAL_SNAPSHOT_DIGEST_CHARS,
        )
    )
}

/// The resource types whose `DeletionPolicy: Snapshot` snapshot is a CALL OF THE OWNING
/// SERVICE'S OWN, with the operation that takes it.
///
/// "For resources that support snapshots, CloudFormation creates a snapshot for the resource
/// before deleting it", and the published list of types that support the policy is wider than
/// the ones whose delete takes a final-snapshot member (Amazon RDS's
/// `FinalDBSnapshotIdentifier`, Amazon Redshift's `FinalClusterSnapshotIdentifier`): an
/// `AWS::EC2::Volume`'s snapshot is an `ec2:CreateSnapshot` of the volume, which `DeleteVolume`
/// models no member for. For such a type the snapshot is taken by the call named here, before
/// the delete; every other type's is the delete's own member
/// ([`super::provisioner::Provisioner::delete`]), and a type that is neither has no snapshot
/// to take.
///
/// Each entry is the template type, the signing name of the service that owns the snapshot,
/// its awsQuery API version and the action: the snapshot is the OWNING service's own record,
/// made through its own wire, so what a stack leaves behind is a snapshot that service's own
/// reads report.
const SNAPSHOT_BY_A_CALL_OF_ITS_OWN: &[(&str, &str, &str, &str)] =
    &[("AWS::EC2::Volume", "ec2", "2016-11-15", "CreateSnapshot")];

/// Take the snapshot a `Snapshot` deletion policy owes for one resource, where that snapshot
/// is a call of the owning service's own ([`SNAPSHOT_BY_A_CALL_OF_ITS_OWN`]).
///
/// `identifier` is the name CloudFormation asks for the snapshot under
/// ([`final_snapshot_identifier`]), which travels as the snapshot's `Description`: EC2 mints
/// the `snap-…` id itself, so the identifier CloudFormation derived is what names the
/// snapshot's provenance rather than its id.
///
/// `Ok(())` for a type whose snapshot this is not the call for — the delete's own member
/// carries it, or there is no snapshot of that type to take — so nothing is asked of any
/// service for it. `Err(refusal)` is the owning service's own answer, which leaves the
/// resource undeleted: the policy exists to preserve the data, so a snapshot that could not
/// be taken is not a resource that may be removed.
async fn take_final_snapshot(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    identifier: &str,
) -> Result<(), Refusal> {
    let Some((_, signing_name, version, action)) = SNAPSHOT_BY_A_CALL_OF_ITS_OWN
        .iter()
        .find(|(resource_type, _, _, _)| *resource_type == resource.resource_type)
    else {
        return Ok(());
    };
    let parameters = vec![
        ("VolumeId".to_string(), resource.physical_resource_id.clone()),
        ("Description".to_string(), identifier.to_string()),
    ];
    call_query(ctx, signing_name, region, version, action, &parameters).await?;
    Ok(())
}

/// A refusal another service answered with: its error CODE and its message, kept apart so
/// a caller branches on the code (as a client does) and never on text a request can
/// influence.
#[derive(Debug, Clone)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

impl ::std::fmt::Display for Refusal {
    /// One line, as the stack's status reason carries it.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        if self.message.is_empty() {
            write!(formatter, "{}", self.code)
        } else {
            write!(formatter, "{}: {}", self.code, self.message)
        }
    }
}

/// What stands in for an error code an answer did not carry: not a code any service
/// answers, so it can never collide with one. An answer that identifies nothing is still
/// a failed create — the status it came back with is what the stack's reason reports.
const UNNAMED_CODE_PREFIX: &str = "HTTP ";

#[cfg(test)]
mod repointed_token_tests;

#[cfg(test)]
mod handler_error_class_tests;

/// The TEARDOWN WALK itself: the pass that asks the owning services to delete a stack's
/// resources, and the re-asking a rollback and a deletion drive over it ([`teardown_walk`]).
/// Its own file so this one stays inside the length the build holds every file to; what the
/// walk is judged by, what it reports back and the entry points that drive it are here.
mod teardown_walk;

/// Which PHYSICAL IDENTIFIER a deployment leaves on the record of a resource it could not
/// carry through, and which identifier its events name ([`reported_identity`]). Its own file
/// for the reason the teardown walk's is: this one stays inside the length the build holds
/// every file to.
mod reported_identity;
mod resource_transitions;
/// The deployment WALK itself ([`reconcile`]): the pass that reconciles what a stack's newly
/// deployed template declares with what the stack already has. Its own file for the reason the
/// teardown walk's is — this one stays inside the length the build holds every file to — and
/// re-exported, so every caller of that pass names it exactly where it named it before.
mod reconcile;
pub use reconcile::*;
pub use resource_transitions::*;
use reported_identity::*;
use teardown_walk::{DELETE_ATTEMPTS, delete_pass, replacement_policies_as_declared};
pub use teardown_walk::unwind;
