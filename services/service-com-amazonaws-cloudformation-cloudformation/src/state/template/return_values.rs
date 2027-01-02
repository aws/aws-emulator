// SPDX-License-Identifier: CC0-1.0

use super::*;

// What a template's outputs and its intrinsic functions are evaluated against, split out so
// this file holds the per-type return values alone. Re-exported, so the one path every caller
// of `Scope` and of an evaluation uses is unchanged.
mod outputs;
// The Amazon EventBridge entries of this catalogue — the resource types and the values their
// `Ref` and `Fn::GetAtt` resolve to — beside the types that reach them.
mod event_bridge;
pub use event_bridge::*;
mod type_names;
// The AWS AppSync types' return values, in a module of their own for the reason it records.
// Re-exported, so the one path every caller of a type name uses is unchanged.
mod appsync;
// The AWS Cloud Map types' return values, in a module of their own for the same reason, and
// re-exported the same way.
mod service_discovery;
mod edge_and_api_identities;
// The per-type `Ref`/`Fn::GetAtt` table itself, split out for the same reason and
// re-exported the same way.
mod ref_and_get_att;
mod published_attributes;
pub use published_attributes::*;
pub(crate) use ref_and_get_att::*;
pub use appsync::*;
pub use service_discovery::*;
pub use edge_and_api_identities::*;
pub use type_names::*;
pub use outputs::*;

// The names of the AWS Backup types beyond the vault, the plan and the selection, and the
// attributes each of them publishes, which live beside the arms that provision them — so this
// catalogue and those arms cannot name the same type or the same attribute differently.
use crate::state::provisioner::backup_resources;

// The two Lake Formation permission types: their own NAMES and the projections of what each
// publishes live beside the arms that provision the grant
// ([`crate::state::provisioner::lake_formation_permissions`]), so this catalogue and the
// provisioner cannot disagree about what identifies one.
pub(super) use crate::state::provisioner::lake_formation_permissions;
// The four Clean Rooms / Clean Rooms ML estate types: their own NAMES and the attributes each
// publishes live beside the arms that provision them
// ([`crate::state::provisioner::cleanrooms_estate`]), so this catalogue and the provisioner
// cannot disagree about what identifies one.
pub(in crate::state) use crate::state::provisioner::cleanrooms_estate;
// The type names, published attributes and ARN paths of the four Clean Rooms
// collaboration-content types, which live beside the arms that provision them
// ([`crate::state::provisioner::cleanrooms_tables`]) for the same reason the estate's do.
pub(in crate::state) use crate::state::provisioner::cleanrooms_tables;
pub(super) use crate::state::provisioner::lake_formation_permissions::{
    LAKEFORMATION_PERMISSIONS, LAKEFORMATION_PRINCIPAL_PERMISSIONS,
};

// The Amazon EMR Serverless APPLICATION: its own NAME, the attributes it publishes, the ARN path
// it is addressed under and the form of the identifier that service mints live beside the arms
// that provision it ([`crate::state::provisioner::emr_serverless_applications`]), so this
// catalogue and the provisioner cannot name the same attribute differently.
pub(in crate::state) use crate::state::provisioner::emr_serverless_applications;

// The three Amazon Redshift Serverless types: their own NAMES and the attributes each
// publishes live beside the arms that provision them
// ([`crate::state::provisioner::redshift_serverless`]), so this catalogue and the provisioner
// cannot name the same attribute differently.
pub(super) use crate::state::provisioner::redshift_serverless;

// The five AWS Resilience Hub V2 types: their own NAMES, the attributes each publishes and the
// parts of each child's composite identity live beside the arms that provision them
// ([`crate::state::provisioner::resiliencehubv2`]), for the same reason.
pub(in crate::state) use crate::state::provisioner::resiliencehubv2;

// The three Security Hub V2 types: their own NAMES and the attributes each publishes live
// beside the arms that provision them
// ([`crate::state::provisioner::securityhub_v2`]), for the same reason.
pub(in crate::state) use crate::state::provisioner::securityhub_v2;

// The two AWS Deadline Cloud licensing types: their own NAMES, the attributes each publishes
// and the parts of the metered product's composite identity live beside the arms that provision
// them ([`crate::state::provisioner::deadline_resources`]), for the same reason.
pub(in crate::state) use crate::state::provisioner::deadline_resources;

// The Amazon AppFlow connector profile: its own NAME and the attributes it publishes live
// beside the arms that provision it
// ([`crate::state::provisioner::appflow_connector_profiles`]), for the same reason.
pub(super) use crate::state::provisioner::appflow_connector_profiles;

// The Amazon AppFlow FLOW: its own NAME and the attribute it publishes live beside the arms
// that provision it ([`crate::state::provisioner::appflow_flows`]), for the same reason.
pub(super) use crate::state::provisioner::appflow_flows;

// The Amazon AppFlow registered CONNECTOR: its own NAME, the property it states its label in
// and the attribute it publishes live beside the arms that provision it
// ([`crate::state::provisioner::appflow_connectors`]), for the same reason.
pub(super) use crate::state::provisioner::appflow_connectors;

// The Amazon CloudWatch Internet Monitor MONITOR: its own NAME, the ARN form it publishes and the
// attributes it publishes live beside the arms that provision it
// ([`crate::state::provisioner::internetmonitor_monitors`]), for the same reason.
pub(in crate::state) use crate::state::provisioner::internetmonitor_monitors;

// The Amazon AppIntegrations data integration: its own NAME and the attributes it publishes
// live beside the arms that provision it
// ([`crate::state::provisioner::appintegrations_data_integrations`]), for the same reason.
pub(super) use crate::state::provisioner::appintegrations_data_integrations;

// The same service's APPLICATION and EVENT INTEGRATION: both types' own NAMES and the
// attributes each publishes live beside the arms that provision them
// ([`crate::state::provisioner::appintegrations_resources`]), for the same reason.
pub(super) use crate::state::provisioner::appintegrations_resources;

// The two IAM Access Analyzer types: their own NAMES, the ARN forms they publish and the
// attributes each of them publishes live beside the arms that provision them
// ([`crate::state::provisioner::access_analyzer`]), so this catalogue and the provisioner
// cannot name the same attribute differently.
pub(in crate::state) use crate::state::provisioner::access_analyzer;

// The two Amazon Web Services Agent Registry types: their own NAMES, the ARN forms they
// publish, the identifier lengths inside those ARNs and the attributes each publishes live
// beside the arms that provision them
// ([`crate::state::provisioner::agent_registry_resources`]), so this catalogue and the
// provisioner cannot name the same attribute differently.
pub(in crate::state) use crate::state::provisioner::agent_registry_resources;

// The three Amazon EFS types: their own NAMES and the names of the attributes each publishes
// live beside the arms that provision them
// ([`crate::state::provisioning::efs_resources`]), for the same reason.
pub(super) use crate::state::provisioning::efs_resources;
// The three Amazon Lex V2 types: their own NAMES, the ARN forms they publish and the
// attributes each of them publishes live beside the arms that provision them
// ([`crate::state::provisioner::lex_bots`]), so this catalogue and the provisioner cannot
// name the same attribute differently.
pub(in crate::state) use crate::state::provisioner::lex_bots;
pub(super) use crate::state::provisioning::efs_resources::{
    EFS_ACCESS_POINT, EFS_FILE_SYSTEM, EFS_MOUNT_TARGET,
};

// The four S3 Files types: their own NAMES, the ARN segments they publish and the names of
// the attributes each publishes live beside the arms that provision them
// ([`crate::state::provisioning::s3files_resources`]), so this catalogue and the provisioner
// cannot name the same attribute differently.
pub(super) use crate::state::provisioning::s3files_resources;
pub(super) use crate::state::provisioning::s3files_resources::{
    S3FILES_ACCESS_POINT, S3FILES_FILE_SYSTEM, S3FILES_FILE_SYSTEM_POLICY, S3FILES_MOUNT_TARGET,
};

// The two IAM Identity Center identity-store types: their own NAMES and the names of the
// attributes each publishes live beside the arms that provision them
// ([`crate::state::provisioning::identitystore_resources`]), so this catalogue and the
// provisioner cannot name the same attribute differently.
pub(super) use crate::state::provisioning::identitystore_resources;
pub(super) use crate::state::provisioning::identitystore_resources::{
    IDENTITYSTORE_GROUP, IDENTITYSTORE_GROUP_MEMBERSHIP,
};

/// Amazon EFS's ARN namespace, which its own model carries as `awsService.arnNamespace`
/// (`elasticfilesystem`) — the service segment of a file system's and an access point's ARN.
pub(super) const EFS_ARN_NAMESPACE: &str = "elasticfilesystem";

/// How many lowercase hexadecimal characters the identifier Amazon EFS mints carries after
/// its prefix: 17, which is the width that service mints its own ids at and which every
/// consumer of one admits (its own members take 8 to 40 digits, and AWS Lambda accepts an
/// access point only as `…:access-point/fsap-[a-f0-9]{17}`).
pub(super) const EFS_ID_HEX_DIGITS: usize = 17;

/// A DNS name with its terminal dot dropped, which is how CloudFormation reports the name of
/// a resource whose return value IS a DNS record name.
///
/// One dot: the root label is written at most once, so a name that carries none is already in
/// this form and is answered as it stands.
pub(super) fn without_terminal_dot(name: &str) -> &str {
    name.strip_suffix('.').unwrap_or(name)
}

/// The key ONE ELEMENT of a list-valued `Fn::GetAtt` attribute is carried under in a
/// resource's attribute map: the attribute's own name and the element's index, in the DOTTED
/// notation `Fn::GetAtt` addresses a path with ("For attributes that return a list, use
/// dotted notation").
///
/// The attribute map is string-valued, so a LIST attribute — a hosted zone's `NameServers`,
/// an endpoint's addresses — is carried element by element, and the attribute's own name
/// resolves to the whole list ([`list_attribute`]). Writing the elements under the path
/// `Fn::GetAtt` already reads means an index named in a template resolves to that element
/// with nothing further to do.
pub fn list_attribute_element(attribute: &str, index: usize) -> String {
    format!("{attribute}.{index}")
}

/// Every element of the list-valued attribute `attribute`, in index order, or `None` where
/// the resource publishes no such list.
///
/// The elements are read by INDEX from the first, so the list is the run the owning service
/// reported ([`list_attribute_element`]) in that service's own order, and a gap ends it
/// rather than silently reordering what follows.
pub fn list_attribute(
    attributes: &BTreeMap<String, String>,
    attribute: &str,
) -> Option<Vec<String>> {
    let mut elements = Vec::new();
    while let Some(element) = attributes.get(&list_attribute_element(attribute, elements.len())) {
        elements.push(element.clone());
    }
    (!elements.is_empty()).then_some(elements)
}

/// Which of the attributes a type publishes are BOOLEAN-valued: a WAF logging configuration's
/// `ManagedByFirewallManager` ("indicates whether the logging configuration was created by
/// Firewall Manager", `LoggingConfiguration$ManagedByFirewallManager` in that service's own
/// model, and a boolean in the resource type's schema too).
///
/// A resource's record holds every attribute as TEXT — one string per attribute — but "Fn::GetAtt
/// returns the value of an attribute from a resource in the template", and what a property of
/// another resource receives is that value with the TYPE the publishing type declares for it: a
/// boolean attribute fed into a boolean property is a boolean, not the text it is stored as, so
/// the owning service's own request validator takes it. This is the catalogue that typing is
/// keyed on ([`resolved_value`]); a type with no entry publishes no boolean return value, so
/// every attribute of it resolves as the text it is stored as.
pub fn published_boolean_attribute_names(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_CONFIGURATION => {
            crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_BOOLEAN_ATTRIBUTES
        }
        _ => &[],
    }
}

/// Whether a resource publishes `attribute` at all: as a value of its own, or as the
/// list-valued attribute its elements make up.
pub fn publishes_attribute(attributes: &BTreeMap<String, String>, attribute: &str) -> bool {
    attributes.contains_key(attribute) || list_attribute(attributes, attribute).is_some()
}

/// The ARN namespace Amazon Web Services Private CA mints its resources under (that
/// model's `awsService.arnNamespace`), which is `acm-pca` rather than the `ACMPCA` its
/// resource types are spelled with.
pub(super) const ACMPCA_ARN_NAMESPACE: &str = "acm-pca";

/// The stand-in a published return value only the OWNING SERVICE can produce — a
/// certification request, a certificate body, a certificate chain — is resolved to before
/// that service has been asked for it.
///
/// A document is not a value these naming rules can compute, and an output or another
/// resource's property may name it before the resource exists, so the attribute carries a
/// value that names the resource and the attribute it stands for.
/// [`super::provisioning::repoint_references`] re-points it at what the owning service
/// really answered, exactly as it re-points a minted identifier. It is deliberately NOT a
/// well-formed PEM body: a request that reaches a service still carrying it is refused by
/// that service rather than taken for a certificate.
///
/// Reached from the rest of this service's state because an arm of [`crate::state::provisioner`]
/// carries its own type's row of this table beside the arms that provision the resource
/// ([`crate::state::provisioner::internetmonitor_monitors::row`]), and such a row stands in for
/// the values only the owning service can produce the same way the rows here do.
pub(in crate::state) fn service_assigned_document(name: &str, attribute: &str) -> String {
    format!("the {attribute} of {name} is not available until it has been created")
}

/// Which of the attributes a type publishes are LIST-valued: a load balancer's
/// `SecurityGroups` ("the IDs of the security groups for the load balancer"), a target
/// group's `LoadBalancerArns` ("the Amazon Resource Name (ARN) of the load balancer that
/// routes traffic to this target group") — each a list in the owning service's own model
/// (`smithy_query(query="shape",shape="LoadBalancer")` /
/// `shape="TargetGroup"`) — and an Amazon MQ broker's per-protocol endpoints and instance
/// addresses, which that type publishes "of each broker instance as a list of strings"
/// ([`MQ_BROKER_LIST_ATTRIBUTES`]), and the Amazon EC2 VPC-network types' own block and
/// address lists (the arms below name them).
///
/// Such an attribute carries its entries as ONE value — the resource's record holds a string
/// per attribute — so a template that wants a single entry of it reads the entries with
/// `Fn::Select`, which is what that function's own documentation says of these attributes:
/// "for attributes that return a list, use `Fn::Select`". This is the catalogue that reading
/// is keyed on ([`super::attribute_items`]); a type with no entry publishes no list-valued
/// return value, so every attribute of it is the one value it reads as.
///
/// It is also what lets a list with NO entries be published at all: the resource's record
/// carries the attribute with the EMPTY value, which is an attribute the resource HAS and
/// resolves to the empty list, where elements carried one per indexed key
/// ([`list_attribute_element`]) can only carry a list that has some.
pub fn published_list_attribute_names(resource_type: &str) -> &'static [&'static str] {
    // Both Amazon Translate types publish the TARGET LANGUAGES that service read off the
    // imported file as a list ("all possible target languages are returned as an array"), so a
    // template that wants one of them reads the entries with `Fn::Select`. Resolved ahead of
    // the table, so the type is read once and a type that is not one of that family's falls
    // through to it.
    let translate =
        crate::state::provisioner::translate_resources::translate_list_attributes(resource_type);
    if !translate.is_empty() {
        return translate;
    }
    // An accelerator's two static ADDRESS SETS, each published as the one value carrying the
    // whole list: "Ipv4Addresses: the array of IPv4 addresses in the IP address set" and the
    // IPv6 set beside it, which is what the owning service reports for the resource
    // (`smithy_query(query="shape",shape="Accelerator")`'s `IpSets`). Resolved ahead of the
    // table for the reason the family above it is.
    let global_accelerator =
        crate::state::provisioner::global_accelerator::list_attribute_names(resource_type);
    if !global_accelerator.is_empty() {
        return global_accelerator;
    }
    match resource_type {
        ELB_LOAD_BALANCER => &["SecurityGroups"],
        ELB_TARGET_GROUP => &["LoadBalancerArns"],
        MQ_BROKER => MQ_BROKER_LIST_ATTRIBUTES,
        // Source: the two Amazon EC2 VPC-network types' own "Return values" sections, read
        // against what that service reports for the resource
        // (`smithy_query(query="shape",shape="Vpc")`, `shape="NetworkInterface"`) — a VPC's
        // "CidrBlockAssociations: a list of IPv4 CIDR block association IDs for the VPC" and
        // "Ipv6CidrBlocks: a list of IPv6 CIDR blocks that are associated with the VPC", and an
        // elastic network interface's "SecondaryPrivateIpAddresses". Each is published as the
        // one value carrying the whole list
        // ([`crate::state::provisioning::ec2_published_attributes`] writes them), which is also
        // what lets a resource with NO entries publish the EMPTY list rather than no attribute
        // at all. (A SUBNET's `Ipv6CidrBlocks` is not one of them: that type's schema marks the
        // property write-only, so no read of a subnet answers it —
        // [`write_only_properties`].)
        EC2_VPC => &["CidrBlockAssociations", "Ipv6CidrBlocks"],
        EC2_NETWORK_INTERFACE => &["SecondaryPrivateIpAddresses"],
        _ => &[],
    }
}

/// Whether the PHYSICAL ID of a resource of this type is assigned by the service that owns
/// it rather than derived from what the template declares.
///
/// For such a type the identifier in force is the one that service minted: it cannot be
/// recomputed from the template, so a later deployment of the same declaration carries the
/// recorded one forward instead of replacing the resource
/// ([`super::StoredStack::deploy_template`]). Every other type's physical id is a function
/// of its declared or generated name, which any deployment recomputes identically.
///
/// Nine types this emulator provisions are in that position: an experiment template's id
/// is minted by FIS (`Ref` returns it, and the type has no name property at all), an AWS
/// WAF Classic regional IPSet's id is minted by `CreateIPSet` ("Ref returns the IPSet ID"),
/// an Amazon Managed Grafana workspace's id is minted by `CreateWorkspace` (`Ref` returns
/// the workspace id, a `^g-[0-9a-f]{10}$` value), where that type's `Name` is only what the
/// create asks for, an Amazon EMR cluster's is the `j-` job-flow id `RunJobFlow` mints
/// ("Ref returns the cluster ID"), where the type's `Name` is only the name the flow runs
/// under, a GuardDuty detector's is minted by `CreateDetector`, which takes no identifier
/// at all, an OpenSearch Serverless collection's `Ref` is the `CollectionId` its create
/// mints — a template declares the collection's NAME, never that id — and an ACM ACME
/// endpoint's is the `AcmeEndpointArn` `CreateAcmeEndpoint` mints, that type declaring no
/// name or identifier property either, and each kind of Amazon MSK cluster's is the
/// `ClusterArn` its create answers with ("Ref returns the ARN of the cluster"), whose
/// resource path carries an identifier Amazon MSK mints beside the declared cluster name.
///
/// The three Route 53 Resolver types are in the same position: that service mints a
/// `rslvr-`-prefixed id for an endpoint, a rule and a rule association, none of its creates
/// takes one, and each type's `Ref` returns that id — the `Name` such a type declares is
/// only "a friendly name that lets you easily find [it] in the Resolver dashboard". Its
/// three DNS Firewall types are the same case ([`ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST`] and
/// its siblings): a domain list, a rule group and a rule group association each carry the
/// `rslvr-`-prefixed id that service minted, which is what their `Ref` returns and what
/// every call on them takes.
///
/// An API Gateway v2 api and an api mapping are two more: `CreateApi` and
/// `CreateApiMapping` take no identifier and answer the `ApiId` / `ApiMappingId` that
/// service assigned, and each type's `Ref` returns that id — the `Name` an api declares is
/// only what the api is called, and a mapping declares no name at all. The integration, the
/// route, the deployment and the authorizer of an api are in exactly that position
/// ([`APIGATEWAYV2_INTEGRATION`] and its siblings): each create answers the id that service
/// minted, which is what the type's `Ref` returns and what the api's other resources name it
/// by — a route's `Target` names its integration as `integrations/<IntegrationId>` and its
/// `AuthorizerId` names an authorizer by the minted id, and no name could stand in for
/// either. (A custom `AWS::ApiGatewayV2::DomainName` is NOT one of them: its identifier is
/// the domain name the template states; nor is an `AWS::ApiGatewayV2::Stage`, whose
/// identifier is the stage name it states.) The INTEGRATION RESPONSE, the ROUTE RESPONSE and
/// the MODEL of an api are three more ([`APIGATEWAYV2_INTEGRATION_RESPONSE`] and its
/// siblings): `CreateIntegrationResponse`, `CreateRouteResponse` and `CreateModel` each take
/// no identifier and answer the one that service assigned, which is what the type's `Ref`
/// returns and the handle every later call on the resource takes.
///
/// An AWS Transfer Family server is one more: `CreateServer` takes no identifier and
/// answers the `ServerId` it assigned, and that type's `Ref` returns the server's ARN,
/// which carries that id — so neither the id nor the ARN can be recomputed from the
/// template.
///
/// The four WAFv2 types are in that position too ([`WAFV2_WEB_ACL`] and its siblings): each
/// create answers an `Id` that service minted, and the entity's ARN carries it, so a
/// deployment can recompute neither.
///
/// A KMS key is one more: `CreateKey` takes no identifier and answers the `KeyId` KMS
/// assigned, that type's `Ref` returns the key id, and the key ARN that identifier is
/// embedded in is what a queue's `KmsMasterKeyId` (or any other reference to the key)
/// resolves through.
///
/// An Amazon Route 53 hosted zone is one more: `CreateHostedZone` takes no identifier and
/// answers the `Z…` id Route 53 assigned, and "Ref returns the hosted zone ID" — the zone's
/// `Name` is only the DNS name it answers for, and no operation of that service takes a name
/// where it takes a zone id. (An `AWS::Route53::RecordSet` is NOT one of them: "Ref returns
/// the record name", which is the `Name` its own declaration states.)
pub fn identity_is_service_assigned(resource_type: &str) -> bool {
    // The three S3 ACCESS GRANTS types are three: `CreateAccessGrantsInstance` takes no
    // identifier at all and answers the `AccessGrantsInstanceArn` S3 Control minted for the
    // account's instance, and `CreateAccessGrantsLocation` and `CreateAccessGrant` answer the
    // `AccessGrantsLocationId` / `AccessGrantId` that service assigned — which is what each
    // type's `Ref` returns and what every later call about one takes. None of the three
    // declares a name a rule could compute an identifier from: a location declares the prefix
    // it scopes and the role it is reached through, and a grant the location, the grantee and
    // the permission ([`crate::state::provisioning::s3control_resources`]).
    if let Some(kind) = crate::state::provisioning::s3control_resources::kind_of(resource_type) {
        if crate::state::provisioning::s3control_resources::identity_is_minted(kind) {
            return true;
        }
    }
    // Both `AWS::WorkSpaces::*` types this emulator creates are in that position: Amazon
    // WorkSpaces MINTS the `AliasId` of a connection alias and the `GroupId` of an IP access
    // control group — `CreateConnectionAlias` takes no identifier at all and `CreateIpGroup` only
    // the name the group is CALLED by — and each type's `Ref` returns what that service minted,
    // which is the handle its every later call on the resource takes
    // ([`crate::state::provisioning::workspaces_resources`]).
    if crate::state::provisioning::workspaces_resources::kind_of(resource_type).is_some() {
        return true;
    }
    // Every `AWS::DataZone::*` type is one: that control plane MINTS the `DomainId` of a
    // governance domain and the identifier of each resource a domain holds, every create
    // taking the name the resource is CALLED by and no identifier of its own, and each
    // type's `Ref` returns what it minted — a domain's identifier, or the domain and that
    // identifier joined for a resource a domain holds. No naming rule could compute any of
    // them, and every later call on the resource takes it
    // ([`crate::state::provisioner::datazone_resources`]).
    crate::state::provisioner::datazone_resources::resource_of(resource_type).is_some()
        // The three AWS Glue SCHEMA REGISTRY types are three more: that service MINTS a
        // five-character id for every registry and embeds it in the registry's ARN and in the
        // ARN of every schema set inside it, and it mints a `SchemaVersionId` UUID for every
        // version registered. A CONNECTION TYPE registration is a fourth: `RegisterConnectionType`
        // answers the `ConnectionTypeArn` that service built for it. Each of those is what the
        // type's `Ref` returns and the handle a client addresses the resource by, so no naming
        // rule could compute one and the declaration states only what the resource is CALLED
        // ([`crate::state::provisioner::glue_schema_registry`],
        // [`crate::state::provisioner::glue_connections`]).
        || matches!(
            resource_type,
            crate::state::provisioner::glue_schema_registry::GLUE_REGISTRY
                | crate::state::provisioner::glue_schema_registry::GLUE_SCHEMA
                | crate::state::provisioner::glue_schema_registry::GLUE_SCHEMA_VERSION
                | crate::state::provisioner::glue_connections::GLUE_CONNECTION_TYPE
        )
        // An `AWS::Glue::UserDefinedFunction` is one more: the type's `Ref` returns the
        // function's ARN, and the naming rules compute the function's NAME — so no stand-in for
        // the ARN exists before the create and the identity in force is the one the create
        // reported ([`crate::state::provisioner::glue_user_defined_functions`]).
        || resource_type
            == crate::state::provisioner::glue_user_defined_functions::GLUE_USER_DEFINED_FUNCTION
        // An `AWS::Translate::Terminology` is one: the ARN Amazon Translate names a custom
        // terminology by carries a REVISION beside the name
        // (`…:terminology/<name>/<revision>`), derived from the imported FILE rather than from
        // anything the declaration states, and that ARN is what the type's `Ref` returns — so
        // no naming rule could compute it and the one the import answered is the identifier in
        // force ([`crate::state::provisioner::translate_resources`]). (An
        // `AWS::Translate::ParallelData` is NOT one: its ARN is `…:parallel-data/<name>`,
        // which any deployment recomputes identically from the declared name.)
        || resource_type
            == crate::state::provisioner::translate_resources::TRANSLATE_TERMINOLOGY
        // Every `AWS::ImageBuilder::*` type is one too: EC2 Image Builder MINTS the ARN every
        // call on a component, a recipe, an infrastructure or distribution configuration and an
        // image pipeline takes, and each type's `Ref` returns it. The ARN carries a NORMALIZED
        // form of the name beside the semantic version — and, for a component build version,
        // the build number that service counted — so no naming rule could compute it, and the
        // `Name` such a declaration states is only what the create asks the resource to be
        // called ([`crate::state::provisioner::imagebuilder_resources`]).
        || crate::state::provisioner::imagebuilder_resources::resource_of(resource_type).is_some()
        // Every `AWS::GlobalAccelerator::*` type is one as well: no create of that family takes
        // an identifier for the resource it makes — a listener is addressed by its accelerator,
        // an endpoint group by its listener — and each answers the ARN Global Accelerator
        // MINTED, carrying a uuid for an accelerator and an attachment and hexadecimal
        // identifiers for the two resources nested under one. That ARN is what each type's
        // `Ref` returns and the handle every later call on the resource takes, so no naming
        // rule could compute it ([`crate::state::provisioner::global_accelerator`]).
        || crate::state::provisioner::global_accelerator::resource_of(resource_type).is_some()
        // An `AWS::ResourceExplorer2::Index` and an `AWS::ResourceExplorer2::View` are two
        // more: Resource Explorer MINTS the `index/<uuid>` ARN `CreateIndex` answers and the
        // `view/<name>/<uuid>` one `CreateView` answers, each of which is what the type's `Ref`
        // returns and the handle every later call on the resource takes — so no naming rule
        // could compute either, an index's declaration stating no name at all and a view's
        // stating only the name inside its ARN
        // ([`crate::state::provisioner::resource_explorer`]). (An
        // `AWS::ResourceExplorer2::DefaultViewAssociation` is NOT one: its `Ref` returns the
        // PRINCIPAL the view is the default for, which is the account itself.)
        || matches!(
            resource_type,
            crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_INDEX
                | crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_VIEW
        )
        // All three `AWS::LicenseManager::*` types are three more: none of
        // `CreateLicenseConfiguration`, `CreateLicense` and `CreateGrant` takes an identifier at
        // all — a declaration states the dimension a configuration counts by, the entitlements a
        // license carries and the principal a grant shares one with — and each answers the ARN
        // that service MINTED, carrying the `lic-`, `l-` or `g-` identifier it drew. That ARN is
        // what the type's `Ref` returns and the handle every later call of that service on the
        // resource takes, so no name a declaration states is the identity and the one in force
        // is what that service answered
        // ([`crate::state::provisioner::license_manager`]).
        || crate::state::provisioner::license_manager::resource_of(resource_type).is_some()
        // The three MINTED `AWS::APIPortal::*` types are three more: `CreateProduct`,
        // `CreateProductPage` and `CreatePortal` each take no identifier at all — a declaration
        // states the product's display name, a page's content and a portal's own content — and
        // each answers the id that service drew together with the ARN it built around it, which
        // is the handle the model names the type by and what every later call on the resource
        // takes. (An `AWS::APIPortal::ProductSharingPolicy` is NOT one: its identity is the
        // product its own declaration names, its put minting nothing
        // ([`crate::state::provisioner::apiportal_resources`]).)
        || matches!(
            crate::state::provisioner::apiportal_resources::resource_of(resource_type),
            Some(
                crate::state::provisioner::apiportal_resources::Resource::Product
                    | crate::state::provisioner::apiportal_resources::Resource::ProductPage
                    | crate::state::provisioner::apiportal_resources::Resource::Portal
            )
        )
        // An EC2 Instance Connect Endpoint is one more: `CreateInstanceConnectEndpoint` takes no
        // identifier and answers the `eice-…` id Amazon EC2 assigned, "Ref returns the ID of the
        // EC2 Instance Connect Endpoint", and every call on one takes that id — the type
        // declares the subnet it sits in and the groups it is associated with, and no name at
        // all ([`crate::state::provisioner::ec2_instance_connect_endpoints`]).
        || resource_type
            == crate::state::provisioner::ec2_instance_connect_endpoints::EC2_INSTANCE_CONNECT_ENDPOINT
        // An `AWS::ServiceCatalog::TagOption` is one more: `CreateTagOption` takes the key and
        // the value and no identifier, answers the `Id` Service Catalog minted for the option,
        // and every call on one — its read, its update, its delete and every association of it
        // — takes that id, which is what the type's `Ref` returns. (Neither association of that
        // family is one: each is identified by what it binds, which its own declaration
        // states.)
        || resource_type
            == crate::state::provisioner::service_catalog_tag_options::SERVICECATALOG_TAG_OPTION
        // An `AWS::EKS::CertificateAuthority` is one more: `CreateCertificateAuthority` takes
        // the cluster the authority is appended to and no identifier at all, and answers the
        // `id` Amazon EKS minted for it — the one every later call on the authority takes
        // (`DescribeCertificateAuthority$certificateAuthorityId` and its siblings), so no
        // naming rule could compute it and the declaration states only which cluster the
        // authority belongs to
        // ([`crate::state::provisioner::eks_capabilities`]). An `AWS::EKS::Capability` is in
        // the same position: "Ref returns the capability ARN", and that ARN carries the
        // identifier Amazon EKS drew for the capability beside the cluster, the kind and the
        // name, so the identity in force is the one the create answered.
        || matches!(
            resource_type,
            crate::state::provisioner::eks_capabilities::EKS_CERTIFICATE_AUTHORITY
                | crate::state::provisioner::eks_capabilities::EKS_CAPABILITY
        )
        || resource_type == APIGATEWAYV2_API
        // A REST API, a resource of one and a deployment of it are three more, for the same
        // reason the API Gateway v2 types below are: `CreateRestApi`, `CreateResource` and
        // `CreateDeployment` each take no identifier for the resource they make and answer
        // the `id` that service assigned, and each type's `Ref` returns that id — the `Name`
        // an api declares is only what the api is called, a resource declares only its path
        // segment and a deployment declares no name at all, and every call on one takes the
        // minted id (`GetRestApi$restApiId`, `PutMethod$resourceId`,
        // `Stage$deploymentId`). (An `AWS::ApiGateway::Stage` is NOT one of them: "Ref
        // returns the stage name", which its own declaration states, and neither is an
        // `AWS::ApiGateway::Method`, which API Gateway addresses by the api, the resource and
        // the verb rather than by an id of its own.)
        || resource_type == APIGATEWAY_REST_API
        || resource_type == APIGATEWAY_RESOURCE
        || resource_type == APIGATEWAY_DEPLOYMENT
        // The four types that govern ACCESS to a REST API are four more, for the reason
        // their own constants record ([`APIGATEWAY_API_KEY`] and its siblings): each
        // create takes no identifier and answers the id API Gateway assigned, every call on
        // one takes that id, and a template declares a name or an association's members
        // rather than any of them.
        || resource_type == APIGATEWAY_API_KEY
        || resource_type == APIGATEWAY_AUTHORIZER
        || resource_type == APIGATEWAY_USAGE_PLAN
        || resource_type == APIGATEWAY_USAGE_PLAN_KEY
        // A method's REQUEST VALIDATOR is one more, for the reason its own constant records
        // ([`APIGATEWAY_REQUEST_VALIDATOR`]): `CreateRequestValidator` takes no identifier
        // and answers the id API Gateway assigned, the method that names it in its
        // `requestValidatorId` takes that id, and a template declares the validator's name
        // and the halves it checks rather than its identifier. (An `AWS::ApiGateway::Model`
        // is NOT one of them: "Ref returns the model name", which its own declaration
        // states, and that name is what every call on a model takes.)
        || resource_type == APIGATEWAY_REQUEST_VALIDATOR
        // A VPC LINK is one more, for the reason its own constant records
        // ([`APIGATEWAY_VPC_LINK`]): `CreateVpcLink` takes no identifier and answers the id
        // API Gateway assigned, every call on a link — and the private integration that
        // reaches a VPC through it — takes that id, and a template declares the link's name
        // rather than its identifier.
        || resource_type == APIGATEWAY_VPC_LINK
        // A CLIENT CERTIFICATE is one more, for the reason its own constant records
        // ([`APIGATEWAY_CLIENT_CERTIFICATE`]): `GenerateClientCertificate` takes no identifier
        // and ISSUES the certificate, answering the `clientCertificateId` API Gateway minted,
        // every call on one — and the stage that presents it to a backend — takes that id, and
        // a template declares the certificate's description rather than its identifier.
        || resource_type == APIGATEWAY_CLIENT_CERTIFICATE
        // A DOCUMENTATION PART is one more, for the reason its own constant records
        // ([`APIGATEWAY_DOCUMENTATION_PART`]): `CreateDocumentationPart` takes no identifier
        // and answers the `id` API Gateway assigned, every call on one takes that id, and a
        // template declares the entity the part documents and its content rather than its
        // identifier. (An `AWS::ApiGateway::DocumentationVersion` is NOT one of them: "Ref
        // returns the documentation version", which its own declaration states, and that
        // version is what every call on a snapshot takes.)
        || resource_type == APIGATEWAY_DOCUMENTATION_PART
        // Every AWS AppSync type is one more, for the reason [`appsync`] records:
        // `CreateGraphqlApi` takes the API's name and no identifier and answers the `apiId`
        // it minted beside the ARN built on it, each child's create is addressed by that id
        // and answers the ARN AppSync built for the child, and `CreateApiKey` answers the key
        // that service generated — none of which a naming rule could compute, and all of
        // which every later call on the resource takes.
        || appsync::is_appsync_type(resource_type)
        // A Cloud Map NAMESPACE and a SERVICE are two more, for the reason
        // [`service_discovery`] records: each namespace create takes the namespace's name and
        // no identifier and reports the `ns-…` id Cloud Map minted through its operation's
        // `Targets`, `CreateService` answers the `srv-…` id it minted, and each type's `Ref`
        // returns that id — which every later call on the resource takes. (An
        // `AWS::ServiceDiscovery::Instance` is NOT one of them: `RegisterInstance$InstanceId`
        // is "an identifier that you want to associate with the instance", so the id in force
        // is the declaration's own.)
        || service_discovery::identity_is_assigned(resource_type)
        // An Amazon EKS pod identity association is one more: that create takes no
        // identifier and answers the ARN and the id Amazon EKS minted for the association,
        // and "Ref returns the association ARN" — a template declares the cluster, the
        // namespace, the service account and the role, never the association's own id.
        || resource_type == EKS_POD_IDENTITY_ASSOCIATION
        // An Amazon ECS TASK SET is one more: `CreateTaskSet` takes no identifier for the task
        // set — a declaration states the cluster, the service, the task definition and the
        // scale — and answers the `TaskSet$id` that service minted, an `ecs-svc/` identifier no
        // naming rule could compute. That id is the last part of this type's own primary
        // identifier, which is what its `Ref` returns
        // ([`crate::state::provisioner::ecs_task_sets::ecs_task_set_identity`]), and the handle
        // `DescribeTaskSets`, `UpdateTaskSet`, `DeleteTaskSet` and
        // `UpdateServicePrimaryTaskSet$primaryTaskSet` each take. (An
        // `AWS::ECS::PrimaryTaskSet` and an `AWS::ECS::ClusterCapacityProviderAssociations` are
        // NOT: every part of each one's identity is a value its own declaration states, so
        // [`composite_identity`] computes it.)
        || resource_type == crate::state::provisioner::ecs_task_sets::ECS_TASK_SET
        // Every Amazon Connect Cases type is one more: that service MINTS the ARN of a case
        // domain, of a template, of a case and of a related item — each create takes the
        // identifiers of the resources ABOVE it and no identifier of its own — and the ARN is
        // the type's primary identifier, which is what its `Ref` returns. The `Name` a domain
        // or a template declares is only what the resource is called, and a case and a related
        // item declare no name at all, so no naming rule could compute any of those ARNs.
        || crate::state::provisioner::cases_resources::resource_of(resource_type).is_some()
        // A State Manager association is one more: `CreateAssociation` takes no identifier
        // for the association — the `Name` a declaration states names the DOCUMENT the
        // association applies, and Systems Manager would refuse it as an association id —
        // and answers the `AssociationId` it minted, which is what "Ref returns the
        // association ID" publishes and what `DescribeAssociation`, `UpdateAssociation` and
        // `DeleteAssociation` each take.
        || resource_type == SSM_ASSOCIATION
        // A MAINTENANCE WINDOW and a target registered with one are two more:
        // `CreateMaintenanceWindow` takes the window's schedule and the `Name` it is CALLED
        // by and answers the `mw-…` `WindowId` Systems Manager minted, and
        // `RegisterTargetWithMaintenanceWindow` takes no identifier for the target at all and
        // answers the `WindowTargetId` it minted — each the handle every call on that
        // resource takes, and neither a value a naming rule here could compute.
        || resource_type == crate::state::provisioner::ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW
        || resource_type
            == crate::state::provisioner::ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW_TARGET
        // ...and so is a TASK registered with one: `RegisterTaskWithMaintenanceWindow` takes no
        // identifier for the task either and answers the `WindowTaskId` it minted, the handle
        // `GetMaintenanceWindowTask`, `UpdateMaintenanceWindowTask` and
        // `DeregisterTaskFromMaintenanceWindow` each take beside the window.
        || resource_type
            == crate::state::provisioner::ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW_TASK
        // An OpsItem is one more: `CreateOpsItem` takes the operational issue's own title,
        // description and source and no identifier at all, and answers the `oi-…` `OpsItemId`
        // it minted — the handle `GetOpsItem` and `UpdateOpsItem` each take, and what this
        // type's `Ref` returns.
        || resource_type == crate::state::provisioner::ssm_ops_items::SSM_OPS_ITEM
        // A resource policy is one more: `PutResourcePolicy` takes the resource the policy is
        // on and the document, no identifier, and answers the `PolicyId` it minted — the handle
        // every later put and the delete each take beside that resource.
        || resource_type
            == crate::state::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY
        // A PATCH BASELINE is one more: `CreatePatchBaseline` takes the `Name` the baseline
        // is CALLED by and the patches it approves, no identifier at all, and answers the
        // `pb-…` `BaselineId` Systems Manager minted — the handle `GetPatchBaseline`,
        // `UpdatePatchBaseline`, `DeletePatchBaseline` and the patch-group registers each
        // take, and what "Ref returns the patch baseline ID" publishes.
        || resource_type == crate::state::provisioning::ssm_patch_baseline::SSM_PATCH_BASELINE
        // An IAM access key is one more: "Ref returns the AWS::IAM::AccessKey resource's
        // access key ID", `CreateAccessKey` takes no identifier — the declaration states
        // only the user the key belongs to — and that id is what every IAM operation on a
        // key takes (`UpdateAccessKey$AccessKeyId`, `DeleteAccessKey$AccessKeyId`) and what
        // a client signs requests with, so the identifier in force is the one IAM minted.
        || resource_type == IAM_ACCESS_KEY
        // Every `AWS::MediaLive::*` type this emulator provisions is one more: each MediaLive
        // create takes the resource's `Name` and no identifier at all and answers the `id` that
        // service assigned together with the ARN built around it, and that id is what the type's
        // `Ref` returns and what every later call of that service on the resource takes
        // (`DescribeInput$InputId`, `DescribeNetwork$NetworkId`,
        // `GetCloudWatchAlarmTemplate$Identifier`). The `Name` a declaration states is only what
        // the resource is CALLED, and no naming rule here could compute the id.
        || crate::state::provisioning::medialive_resources::kind_of(resource_type).is_some()
        // Every `AWS::MediaConnect::*` type this emulator provisions is one too: no create of
        // that family takes an identifier for the resource it makes — a flow and a gateway take
        // the name the resource is CALLED by, a source, an output, a media stream and a VPC
        // interface are addressed by the flow they are attached to, and the router estate takes
        // names alone — and each answers the ARN MediaConnect built around the id it assigned,
        // which is what the type's `Ref` returns and what every later call of that service on the
        // resource takes (`DescribeFlow$FlowArn`, `DescribeGateway$GatewayArn`,
        // `GetRouterInput$Arn`). No naming rule here could compute that id
        // ([`crate::state::provisioning::mediaconnect_resources`]).
        || crate::state::provisioning::mediaconnect_resources::kind_of(resource_type).is_some()
        // An IAM managed policy is one more: "Ref returns the ARN of the managed policy",
        // the handle every IAM operation on one takes (`GetPolicy$PolicyArn`,
        // `AttachRolePolicy$PolicyArn`), and `CreatePolicy` is what answers it — built from
        // the account and the path IAM created the policy under rather than from the name
        // the template declared.
        || resource_type == "AWS::IAM::ManagedPolicy"
        || resource_type == APIGATEWAYV2_API_MAPPING
        || resource_type == APIGATEWAYV2_INTEGRATION
        || resource_type == APIGATEWAYV2_ROUTE
        || resource_type == APIGATEWAYV2_DEPLOYMENT
        || resource_type == APIGATEWAYV2_AUTHORIZER
        || resource_type == APIGATEWAYV2_INTEGRATION_RESPONSE
        || resource_type == APIGATEWAYV2_ROUTE_RESPONSE
        || resource_type == APIGATEWAYV2_MODEL
        // A ROUTING RULE of a custom domain name is one more: `CreateRoutingRule` takes no
        // identifier for the rule — a declaration states the domain it is on, its priority,
        // its conditions and its actions — and answers the id API Gateway v2 minted together
        // with the ARN it built around that id, which is this type's primary identifier and
        // the handle `GetRoutingRule`, `PutRoutingRule` and `DeleteRoutingRule` address one
        // by.
        || resource_type == APIGATEWAYV2_ROUTING_RULE
        // A VPC LINK of the account is one more: `CreateVpcLink` takes the link's name, its
        // subnets and its security groups and no identifier at all, and answers the
        // `VpcLinkId` API Gateway v2 minted — the handle `GetVpcLink`, `UpdateVpcLink` and
        // `DeleteVpcLink` address one by, and the value a private integration's
        // `ConnectionId` names it with.
        || resource_type == APIGATEWAYV2_VPC_LINK
        // A PORTAL PRODUCT is one more: `CreatePortalProduct` takes the product's display
        // name, its description and its tags and no identifier at all, and answers the
        // `portalProductId` API Gateway v2 minted together with the ARN it built around that
        // id — the type's primary identifier, which is what its `Ref` returns, and the handle
        // the tagging calls take, while the id inside it is what `GetPortalProduct`,
        // `UpdatePortalProduct` and `DeletePortalProduct` address one by.
        || resource_type
            == crate::state::provisioner::apigatewayv2_portal_products::APIGATEWAYV2_PORTAL_PRODUCT
        // An Amazon SNS subscription's identity is the ARN `Subscribe` answers with: it
        // carries an id SNS mints per subscription, which no naming rule could compute.
        || resource_type == SNS_SUBSCRIPTION
        // An Amazon Rekognition Custom Labels DATASET is one more: `CreateDataset` takes no
        // identifier for the dataset — a declaration states the project it belongs to, which
        // half of that project's data it is and the source its entries come from — and answers
        // the `DatasetArn` that service minted, whose own pattern ends in a numeric segment
        // Rekognition assigns (`project/…/dataset/(train|test)/[0-9]+`). That ARN is what the
        // type's `Ref` returns and the one handle `DescribeDataset`, `UpdateDatasetEntries` and
        // `DeleteDataset` each take. (An `AWS::Rekognition::Collection` is NOT one of them: its
        // `CollectionId` is the id its own declaration states, and an
        // `AWS::Rekognition::Project` is identified by the `ProjectName` it states.)
        || resource_type == crate::state::provisioner::rekognition_resources::REKOGNITION_DATASET
        // The two Application Auto Scaling types are the same case from the other side: a
        // scalable target's physical id is the
        // `<ResourceId>|<ScalableDimension>|<ServiceNamespace>` composite that service
        // identifies the target by ("scalable targets are uniquely identified by the
        // combination of resource ID, scalable dimension, and namespace"), and a scaling
        // policy's is the `PolicyARN` its own `PutScalingPolicy` answers — neither type
        // declares a name for the naming rules to compute an identifier from, so the id in
        // force is the one its create answered
        // ([`crate::state::provisioning::application_auto_scaling`]). A policy that names its
        // target by `Ref` therefore resolves to that composite, which is what
        // `ScalingTargetId` takes.
        || resource_type
            == crate::state::provisioning::application_auto_scaling::APPLICATION_AUTO_SCALING_SCALABLE_TARGET
        || resource_type
            == crate::state::provisioning::application_auto_scaling::APPLICATION_AUTO_SCALING_SCALING_POLICY
        // An Amazon EC2 Auto Scaling SCALING POLICY is one more, from the same side: "Ref
        // returns the Amazon Resource Name (ARN) of the scaling policy"
        // (`AWS::AutoScaling::ScalingPolicy`, Return values), and that ARN is the one
        // `PutScalingPolicy` MINTS — it carries a value Amazon EC2 Auto Scaling draws per policy
        // beside the group and the policy name
        // ([`crate::state::provisioner::auto_scaling_policies`] reads it back off that service),
        // so no naming rule here could compute it and it is the one handle `ExecutePolicy` and
        // `DeletePolicy` resolve to a policy by on their own. The policy's NAME is still
        // CloudFormation's — that is what the put is made under — and the identity in force is
        // the ARN that service answered, which is what an in-place edit of the policy must leave
        // standing.
        || resource_type
            == crate::state::provisioner::auto_scaling_policies::AUTOSCALING_SCALING_POLICY
        // An Amazon Athena NAMED QUERY is one more: `CreateNamedQuery` takes the query's
        // `Name`, the database and the SQL and no identifier of its own, and answers the
        // `NamedQueryId` Athena minted, which is what "Ref returns the named query ID"
        // publishes and what `GetNamedQuery`, `UpdateNamedQuery` and `DeleteNamedQuery` each
        // take — a workgroup may hold two queries under one name, so the declared name could
        // not stand in for that id
        // ([`crate::state::provisioning::athena_resources`]). (An `AWS::Athena::WorkGroup` and
        // an `AWS::Athena::DataCatalog` are NOT: each is created UNDER the name its
        // declaration states, which is what every Athena call on one takes.)
        || resource_type == crate::state::provisioning::athena_resources::ATHENA_NAMED_QUERY
        || resource_type == FIS_EXPERIMENT_TEMPLATE
        // The five `AWS::NetworkManager::*` types that are OBJECTS of AWS Network Manager are
        // five more: `CreateGlobalNetwork` takes no identifier at all and answers the
        // `GlobalNetworkId` that service minted ("Ref returns the global network id"), and
        // `CreateSite`, `CreateDevice`, `CreateLink` and `CreateConnection` each take the global
        // network and no identifier of their own and answer the `…Id` it minted — which,
        // together with the global network, is the type's primary identifier and what its `Ref`
        // returns, so no declaration could carry it and no naming rule could recompute it
        // ([`crate::state::provisioner::network_manager`]). (The three BINDINGS of that service
        // are NOT: each is identified by exactly what its own declaration states
        // ([`composite_identity_properties`]).)
        || resource_type == crate::state::provisioner::network_manager::NETWORKMANAGER_GLOBAL_NETWORK
        || resource_type == crate::state::provisioner::network_manager::NETWORKMANAGER_SITE
        || resource_type == crate::state::provisioner::network_manager::NETWORKMANAGER_DEVICE
        || resource_type == crate::state::provisioner::network_manager::NETWORKMANAGER_LINK
        || resource_type == crate::state::provisioner::network_manager::NETWORKMANAGER_CONNECTION
        || resource_type == WAF_REGIONAL_IP_SET
        || resource_type == WAFV2_WEB_ACL
        || resource_type == WAFV2_RULE_GROUP
        || resource_type == WAFV2_IP_SET
        || resource_type == WAFV2_REGEX_PATTERN_SET
        || resource_type == GRAFANA_WORKSPACE
        // The three Amazon Managed Service for Prometheus types whose identity that service
        // mints are three more. `CreateWorkspace` takes no identifier at all — a template
        // declares an alias, which is only what the workspace is CALLED and need not be unique
        // — and answers the `ws-`-prefixed `workspaceId` it drew, which the ARN its `Ref`
        // returns carries; `CreateAnomalyDetector` answers the `ad-`-prefixed
        // `anomalyDetectorId` it drew, whose ARN carries that workspace id beside it; and a rule
        // groups namespace's ARN is `rulegroupsnamespace/<workspaceId>/<name>`, so it carries
        // that minted workspace id too. (An `AWS::APS::ResourcePolicy` is NOT one of them: its
        // identity is the `WorkspaceArn` its own declaration states.)
        || resource_type == APS_WORKSPACE
        || resource_type == APS_ANOMALY_DETECTOR
        || resource_type == APS_RULE_GROUPS_NAMESPACE
        || resource_type == EMR_CLUSTER
        // An Amazon EMR STUDIO is one more: `CreateStudio` takes no identifier — a template
        // declares the Studio's `Name`, the network it runs in and the roles it assumes —
        // and answers the `es-…` `StudioId` that service minted, which is what "Ref returns
        // the Studio ID" publishes and what `DescribeStudio`, `UpdateStudio`,
        // `DeleteStudio` and every session mapping on the Studio each take.
        || resource_type == crate::state::provisioner::emr_resources::EMR_STUDIO
        || resource_type == GUARDDUTY_DETECTOR
        // The two CloudFront types this emulator provisions are the same case: neither
        // `CreateDistribution` nor `CreateOriginAccessControl` takes an identifier — a
        // template declares a configuration, never an id — and each answers the `E…`
        // identifier CloudFront minted, which is what "Ref returns the distribution ID" and
        // "Ref returns the origin access control's unique identifier" publish and what every
        // CloudFront call on the resource takes.
        || resource_type == CLOUDFRONT_DISTRIBUTION
        || resource_type == CLOUDFRONT_ORIGIN_ACCESS_CONTROL
        // A cache policy, an origin request policy, a response headers policy, a public key
        // and a key group are the same case: `CreateCachePolicy`,
        // `CreateOriginRequestPolicy`, `CreateResponseHeadersPolicy`, `CreatePublicKey` and
        // `CreateKeyGroup` each take a CONFIGURATION and no identifier,
        // and each answers the id CloudFront minted — the UUID of a policy or a group, the
        // `K`-prefixed id of a key — which is what "Ref returns the cache policy's unique
        // identifier", "Ref returns the public key ID" and "Ref returns the key group ID"
        // publish and what every CloudFront call on one of them takes (a cache behaviour's
        // `CachePolicyId`, a key group's `Items`, `GetKeyGroup$Id`).
        || resource_type == CLOUDFRONT_CACHE_POLICY
        || resource_type == CLOUDFRONT_ORIGIN_REQUEST_POLICY
        || resource_type == CLOUDFRONT_RESPONSE_HEADERS_POLICY
        || resource_type == CLOUDFRONT_ORIGIN_ACCESS_IDENTITY
        || resource_type == CLOUDFRONT_PUBLIC_KEY
        || resource_type == CLOUDFRONT_KEY_GROUP
        // A connection function and a connection group are two more:
        // each create takes the resource's NAME and no identifier, and each answers an
        // identity that service minted — the function's id and ARN, the group's id — which is
        // what each type's `Ref` returns and what every CloudFront call on one of them takes
        // (`PublishConnectionFunction$Id`, a distribution tenant's `ConnectionGroupId`). A KEY
        // VALUE STORE is not: its identity is the NAME its declaration states, which is what
        // every control-plane call on a store binds, so the identity is one the naming rules
        // compute rather than one that service assigns.
        || resource_type == CLOUDFRONT_FUNCTION
        || resource_type == CLOUDFRONT_CONNECTION_FUNCTION
        || resource_type == CLOUDFRONT_CONNECTION_GROUP
        // A VPC ORIGIN is one more: `CreateVpcOrigin` takes the endpoint CONFIGURATION and no
        // identifier, and answers the `vo_…` id CloudFront minted together with the ARN built
        // around it — which is what "Ref returns the VPC origin ID" publishes and what every
        // call on one takes (`GetVpcOrigin$Id`, `DeleteVpcOrigin$Id`, an origin's
        // `VpcOriginConfig$VpcOriginId`).
        || resource_type == CLOUDFRONT_VPC_ORIGIN
        // A TRUST STORE is one more: `CreateTrustStore` takes the store's NAME and the CA
        // certificates bundle it is built from and no identifier, and answers the `ts_…` id
        // CloudFront minted together with the ARN built around it — which is what that type's
        // `Ref` returns and what every call on one takes (`UpdateTrustStore$Id`,
        // `DeleteTrustStore$Id`, a distribution's `TrustStoreConfig$TrustStoreId`).
        || resource_type == CLOUDFRONT_TRUST_STORE
        // A GuardDuty trusted IP list is the same case: `CreateIPSet` takes no identifier
        // for the list — the `Name` a declaration states is only the user-friendly name of
        // the IPSet — and answers the `IpSetId` GuardDuty minted, which is what that
        // type's `Ref` returns and what every GuardDuty call on the list takes.
        || resource_type == GUARDDUTY_IP_SET
        // An AWS Lambda function VERSION is the same case: `PublishVersion` takes no
        // identifier for the version — the declaration states the function it is published
        // from — and answers the number Lambda allocated, which "Ref returns the ARN of the
        // function version" embeds and which every call on the version takes as its
        // qualifier.
        || resource_type == LAMBDA_VERSION
        // A LAYER VERSION is one more, for the reason [`lambda_layer_version`] records: "Ref
        // returns the ARN of the layer version", and that ARN carries the VERSION NUMBER
        // Lambda allocated ("each time you call PublishLayerVersion with the same layer name,
        // a new version is created") — a template declares the layer's name and its content,
        // never that number, and `GetLayerVersion`, `DeleteLayerVersion` and a function's own
        // `Layers` each take the ARN carrying it.
        || resource_type
            == crate::state::provisioning::lambda_layer_version::LAMBDA_LAYER_VERSION
        // An EVENT SOURCE MAPPING is one more, for the reason
        // [`lambda_event_source_mapping`] records: `CreateEventSourceMapping` takes no
        // identifier for the mapping — a declaration states the event source and the function
        // it wires together — and answers the `UUID` Lambda assigned, which is what "Ref
        // returns the event source mapping's ID" publishes and what `GetEventSourceMapping`,
        // `UpdateEventSourceMapping` and `DeleteEventSourceMapping` each take. The type
        // declares no name at all, so nothing else could say which mapping a re-deploy means.
        || resource_type
            == crate::state::provisioning::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING
        // An AWS Step Functions state machine VERSION is the same case:
        // `PublishStateMachineVersion` takes no identifier for the version — the declaration
        // states the machine it is published from — and answers the ARN that service minted,
        // which carries the version number it allocated. An ALIAS of one is too: its ARN is
        // built on the state machine the versions it routes to belong to, which the
        // declaration names only through those versions, and
        // `CreateStateMachineAlias` is what answers it. Each ARN is what that type's `Ref`
        // returns and what every Step Functions call on the resource takes
        // ([`crate::state::provisioning::step_functions_versions_and_aliases`]).
        || resource_type
            == crate::state::provisioning::step_functions_versions_and_aliases::STEP_FUNCTIONS_STATE_MACHINE_VERSION
        || resource_type
            == crate::state::provisioning::step_functions_versions_and_aliases::STEP_FUNCTIONS_STATE_MACHINE_ALIAS
        || resource_type == KMS_KEY
        // All three Amazon EFS types are in the same position: `CreateFileSystem`,
        // `CreateAccessPoint` and `CreateMountTarget` each take NO identifier for the resource
        // they make — none of the three types declares a name at all, a file system's name
        // being a tag of its own tag set — and each answers the identifier that service minted
        // (`fs-`, `fsap-`, `fsmt-`), which is what the type's `Ref` returns and the handle
        // every later Amazon EFS call on the resource takes
        // ([`crate::state::provisioning::efs_resources`]).
        || resource_type == EFS_FILE_SYSTEM
        || resource_type == EFS_ACCESS_POINT
        || resource_type == EFS_MOUNT_TARGET
        // The three S3 Files types that MINT a resource are in the same position:
        // `CreateFileSystem`, `CreateAccessPoint` and `CreateMountTarget` each take no
        // identifier for the resource they make — none of the four types declares a name at
        // all, a file system's name being the `Name` tag of its own tag set — and each answers
        // the identity that service assigned (the file system's ARN, the access point's
        // `fsap-` id, the mount target's `fsmt-` id), which is what the type's `Ref` returns
        // and the handle every later call of that service on the resource takes
        // ([`crate::state::provisioning::s3files_resources`]). (A FILE SYSTEM POLICY is NOT
        // one of them: its identity is the file system the declaration itself names.)
        || resource_type == S3FILES_FILE_SYSTEM
        || resource_type == S3FILES_ACCESS_POINT
        || resource_type == S3FILES_MOUNT_TARGET
        // A SageMaker AI Studio DOMAIN is in the same position: `CreateDomain` takes the
        // domain's `DomainName` and no identifier for it, and answers the `d-…` `DomainId`
        // SageMaker assigned — "Ref returns the domain ID", which is the handle
        // `DescribeDomain`, `DeleteDomain` and every member's own create take, and which the
        // type's `DomainId` pattern (`^d-(-*[a-z0-9]){1,61}$`) constrains so that a name is a
        // value that API rejects where an id is required
        // ([`crate::state::provisioning::sagemaker_studio`]). (A USER PROFILE and a SPACE are
        // NOT in it: each is identified by the PAIR its own API addresses it by, which the
        // declaration itself states — see [`composite_identity_properties`].)
        || resource_type == crate::state::provisioning::sagemaker_studio::SAGEMAKER_DOMAIN
        // The lineage ARTIFACT and the MODEL PACKAGE of that same service are two more:
        // `CreateArtifact` takes no identifier for the artifact — its `ArtifactName` is optional
        // and names an artifact in no call at all, while `DescribeArtifact` and `DeleteArtifact`
        // each take the `ArtifactArn` that service minted — and a model package registered IN a
        // group carries the VERSION that service allocated inside the `ModelPackageArn`
        // `CreateModelPackage` answers, which no template states and which every later call on
        // the package takes ([`crate::state::provisioning::sagemaker_ai_entities`]).
        || resource_type == crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_ARTIFACT
        || resource_type
            == crate::state::provisioning::sagemaker_ai_entities::SAGEMAKER_MODEL_PACKAGE
        || resource_type == AOSS_COLLECTION
        // An OpenSearch Serverless managed interface ENDPOINT is the same case:
        // `CreateVpcEndpoint` takes the endpoint's `name` and no identifier for it, and
        // answers the `vpce-…` `id` that service minted — which `VpcEndpointId`'s own
        // `^vpce-[0-9a-z]*$` constrains, so a name is a value that service's API rejects
        // where an id is required — and that id is what `BatchGetVpcEndpoint`,
        // `UpdateVpcEndpoint` and `DeleteVpcEndpoint` each take.
        || resource_type == AOSS_VPC_ENDPOINT
        || resource_type == ACM_ACME_ENDPOINT
        // ...and the DOMAIN VALIDATION under one is the same case:
        // `CreateAcmeDomainValidation` takes no identifier for the validation — the
        // declaration states the endpoint it authorizes, the domain it validates and the
        // prevalidation ownership is proved with — and answers the
        // `AcmeDomainValidationArn` ACM minted, which every later call on the validation
        // takes.
        || resource_type == crate::state::provisioner::acm_resources::ACM_ACME_DOMAIN_VALIDATION
        // ...and the EXTERNAL ACCOUNT BINDING of one is the same case:
        // `CreateAcmeExternalAccountBinding` takes no identifier for the binding — the
        // declaration states the endpoint it belongs to and the role it authorizes — and
        // answers the `AcmeExternalAccountBindingArn` ACM minted, which every later call on
        // the binding takes.
        || resource_type
            == crate::state::provisioner::acm_resources::ACM_ACME_EXTERNAL_ACCOUNT_BINDING
        // An ACM certificate is the same case: `RequestCertificate` takes no identifier
        // and answers the `CertificateArn` ACM minted, and that type's `Ref` returns that
        // ARN — a template declares the domain the certificate covers, never its id.
        || resource_type == ACM_CERTIFICATE
        // An Amazon Web Services Private CA certificate authority is the same case:
        // `CreateCertificateAuthority` takes no identifier and answers the
        // `CertificateAuthorityArn` that service minted, and "Ref returns the Amazon
        // Resource Name (ARN) of the private CA" — a template declares the CA's key, its
        // signing algorithm and its subject, never its id.
        || resource_type == ACMPCA_CERTIFICATE_AUTHORITY
        // A certificate that private CA issued is one more: `IssueCertificate` takes no
        // identifier and answers the `CertificateArn` it minted — which carries the SERIAL
        // that service allocated, so no naming rule could compute it — and that type's
        // `Ref` returns that ARN. A template declares the certification request and the
        // validity, never the certificate's id.
        || resource_type == ACMPCA_CERTIFICATE
        || resource_type == MSK_CLUSTER
        || resource_type == MSK_SERVERLESS_CLUSTER
        // An Amazon MSK CONFIGURATION is the same case: `CreateConfiguration` takes the
        // configuration's NAME and answers the `Arn` it minted, whose resource path carries
        // an identifier and an ordinal that service allocated — so the ARN that type's `Ref`
        // returns cannot be recomputed from the template.
        || resource_type == MSK_CONFIGURATION
        || resource_type == ROUTE53RESOLVER_ENDPOINT
        || resource_type == ROUTE53RESOLVER_RULE
        || resource_type == ROUTE53RESOLVER_RULE_ASSOCIATION
        || resource_type == ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST
        || resource_type == ROUTE53RESOLVER_FIREWALL_RULE_GROUP
        || resource_type == ROUTE53RESOLVER_FIREWALL_RULE_GROUP_ASSOCIATION
        // The QUERY LOGGING configuration and its association are two more, for the reason
        // [`ROUTE53RESOLVER_QUERY_LOGGING_CONFIG`] records: a template declares the
        // configuration's name and the destination it delivers to, and the VPC an association
        // puts under it, never an id — each create answers the `Id` that service minted, which
        // is what the type's `Ref` returns and what every later call on the resource takes.
        || resource_type == ROUTE53RESOLVER_QUERY_LOGGING_CONFIG
        || resource_type == ROUTE53RESOLVER_QUERY_LOGGING_CONFIG_ASSOCIATION
        // The two per-VPC BEHAVIOUR configurations are two more: a declaration of one states
        // the VPC it configures ([`ROUTE53RESOLVER_CONFIG`]), and the `Id` the type's `Ref`
        // returns is the one Route 53 Resolver holds that VPC's configuration under — no
        // naming rule computes it from the VPC id.
        || resource_type == ROUTE53RESOLVER_CONFIG
        || resource_type == ROUTE53RESOLVER_DNSSEC_CONFIG
        // ...and so is the Resolver on an Outpost, whose id that service mints while the
        // declaration states the Outpost and the instances
        // ([`ROUTE53RESOLVER_OUTPOST_RESOLVER`]).
        || resource_type == ROUTE53RESOLVER_OUTPOST_RESOLVER
        || resource_type == ROUTE53_HOSTED_ZONE
        // An Amazon Route 53 health check is one more: `CreateHealthCheck` takes no
        // identifier and answers the id Route 53 assigned, "Ref returns the health check
        // ID", and that id is what `GetHealthCheck` and a record set's own `HealthCheckId`
        // take — the type declares no name a rule could compute it from.
        || resource_type == ROUTE53_HEALTH_CHECK
        // The three further Amazon Route 53 types are three more, for the reason their own
        // constants record ([`ROUTE53_CIDR_COLLECTION`] and its siblings): each create
        // answers an identifier that service minted — a collection's UUID, a reusable
        // delegation set's `N…` id, a traffic policy's id — and every call on one takes it,
        // while a template declares a name, a caller reference or a document rather than
        // any of them.
        || resource_type == ROUTE53_CIDR_COLLECTION
        || resource_type == ROUTE53_DELEGATION_SET
        || resource_type == ROUTE53_TRAFFIC_POLICY
        // An Amazon RDS Proxy target group is one more: a proxy comes up WITH the one
        // target group it has, so a declaration of this type states the proxy and the
        // databases the group routes to, never an identifier — and that type's `Ref`
        // returns the `TargetGroupArn` Amazon RDS minted for the group, which is what
        // every call that reports one carries.
        || resource_type == RDS_DB_PROXY_TARGET_GROUP
        || resource_type == TRANSFER_SERVER
        // The four AWS Transfer Family resources beside the server are four more, for the
        // reason their own arms record ([`crate::state::provisioner::transfer_resources`]):
        // `ImportCertificate`, `CreateProfile`, `CreateWorkflow` and `CreateConnector` each
        // take no identifier for the resource they make and answer the one that service
        // assigned — a `cert-`, `p-`, `w-` or `c-` id — which is what each type's `Ref`
        // returns and the handle every later call of that service on the resource takes. A
        // declaration states the certificate's material, the profile's AS2 identifier, the
        // workflow's steps or the connector's endpoint, never any of those ids.
        || resource_type == crate::state::provisioner::transfer_resources::TRANSFER_CERTIFICATE
        || resource_type == crate::state::provisioner::transfer_resources::TRANSFER_PROFILE
        || resource_type == crate::state::provisioner::transfer_resources::TRANSFER_WORKFLOW
        || resource_type == crate::state::provisioner::transfer_resources::TRANSFER_CONNECTOR
        // An Amazon MQ broker is one more: `CreateBroker` takes the broker's NAME and
        // answers with the `brokerId` Amazon MQ generated for it, which is the id that
        // type's `Ref` returns and the one every `mq` operation addresses a broker by.
        || resource_type == MQ_BROKER
        // An Amazon MQ CONFIGURATION is the same case: `CreateConfiguration` takes the
        // configuration's NAME and answers with the `Id` Amazon MQ generated for it, which
        // is the id that type's `Ref` returns and the `@httpLabel` every call on a
        // configuration takes.
        || resource_type == MQ_CONFIGURATION
        // An AWS Backup plan and one of its resource selections are two more:
        // `CreateBackupPlan` takes no identifier and answers the `BackupPlanId` it minted
        // (which is what that type's `Ref` returns), and `CreateBackupSelection` answers
        // the `SelectionId` it assigned to the selection it created. A template declares
        // the plan's BODY and the selection's, never either id. (An `AWS::Backup::
        // BackupVault` is NOT one of them: its identifier is the vault name the template
        // states.)
        || resource_type == BACKUP_PLAN
        || resource_type == BACKUP_SELECTION
        // An AWS Backup audit REPORT PLAN is one more: `CreateReportPlan` takes the plan's NAME
        // and answers the `ReportPlanArn` AWS Backup minted, which carries a uniquifier after
        // that name — the type's primary identifier, which is what its `Ref` returns — so the
        // identifier in force is the one that service assigned. (An air-gapped VAULT, a RESTORE
        // TESTING plan and a TIERING configuration are not: each one's identifier is the name
        // the template states.)
        || resource_type == backup_resources::BACKUP_REPORT_PLAN
        // An AWS Backup LEGAL HOLD is one more: `CreateLegalHold` takes no identifier for the
        // hold at all — a declaration states its title, its description and the recovery points
        // it selects — and answers the `LegalHoldArn` AWS Backup minted around the `LegalHoldId`
        // it assigned, which is the type's primary identifier and what its `Ref` returns.
        || resource_type == crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD
        // An Amazon Bedrock guardrail is one more: `CreateGuardrail` takes the guardrail's
        // NAME and answers the `guardrailId` Amazon Bedrock minted (`^[a-z0-9]+$`) with the
        // ARN built around it, which is the identity every guardrail API takes as its
        // `guardrailIdentifier` — a pattern the name itself does not satisfy — so neither
        // the id nor the ARN can be computed from the template.
        || resource_type == BEDROCK_GUARDRAIL
        // An Amazon Bedrock KNOWLEDGE BASE is the same case: `CreateKnowledgeBase` takes the
        // knowledge base's NAME and answers the `knowledgeBaseId` Amazon Bedrock Agent minted
        // (`^[0-9a-zA-Z]{10}$`, exactly ten alphanumeric characters), "Ref returns the
        // knowledge base ID", and that id is the `knowledgeBaseId` every knowledge-base API
        // takes — a pattern no name CloudFormation decides can satisfy — so the identifier in
        // force is the one that service answered.
        || resource_type == BEDROCK_KNOWLEDGE_BASE
        // An Amazon Bedrock DATA SOURCE of one of those knowledge bases is the same case:
        // `CreateDataSource` takes the data source's NAME and answers the `dataSourceId`
        // Amazon Bedrock Agent minted (`^[0-9a-zA-Z]{10}$`), which every later call on the
        // data source takes beside the knowledge base's own id — and the type's primary
        // identifier, which is what `Ref` returns, is that pair
        // ([`bedrock_data_source_identity`]). No name CloudFormation decides satisfies that
        // pattern, so the identifier in force is the one that service answered.
        || resource_type == BEDROCK_DATA_SOURCE
        // An Amazon Bedrock RETRIEVAL INSTRUCTION is the same case:
        // `CreateRetrievalInstruction` takes the instruction's NAME and answers the
        // `retrievalInstructionId` Amazon Bedrock Agent minted (`^[a-z0-9]{10}$`, exactly ten
        // lower-case alphanumeric characters) with the `retrieval-instruction/<id>` ARN built
        // around it — the ARN that type's `Ref` returns, whose last path segment is the label
        // every call on one binds. No name CloudFormation decides is either, so the identity in
        // force is the one that service answered.
        || resource_type == BEDROCK_RETRIEVAL_INSTRUCTION
        // An Amazon Bedrock FLOW is the same case: `CreateFlow` takes the flow's NAME and
        // answers the `id` Amazon Bedrock Agent minted (`^[0-9a-zA-Z]{10}$`) with the
        // `flow/<id>` ARN built around it, which is the ARN that type's `Ref` returns and the
        // identity every flow API — the build-time calls and the runtime `InvokeFlow` alike —
        // addresses a flow by, so neither the id nor the ARN can be computed from the
        // template.
        || resource_type == BEDROCK_FLOW
        // The four Amazon Bedrock Agent AUTHORING types are four more. `CreatePrompt` takes the
        // prompt's NAME and answers the `id` it minted (`^[0-9a-zA-Z]{10}$`) with the
        // `prompt/<id>` ARN around it; `CreatePromptVersion` and `CreateFlowVersion` take the
        // resource to cut from and NUMBER the version they cut (`^[0-9]{1,5}$`), which is the
        // only handle a later read of one takes; and `CreateFlowAlias` takes the alias's NAME
        // and answers the `id` it minted with the `flow/<flowId>/alias/<id>` ARN around it. No
        // name CloudFormation decides is any of those, so the identity in force for each is the
        // one that service answered — a flow version's being the flow and the number together
        // ([`bedrock_flow_version_identity`]).
        || resource_type == BEDROCK_PROMPT
        || resource_type == BEDROCK_PROMPT_VERSION
        || resource_type == BEDROCK_FLOW_VERSION
        || resource_type == BEDROCK_FLOW_ALIAS
        // The six Amazon Bedrock AgentCore types a stack really creates are six more: none of
        // their creates takes an identifier, and each answers the one that control plane
        // minted — an `agentRuntimeId` and a `memoryId` of the form `<name>-<10 characters>`,
        // a `gatewayId` of the same form lower-cased, a `targetId` of exactly ten
        // alphanumerics, and a `codeInterpreterId` / `browserId` — which is what every later
        // call on the resource takes and what that type's `Ref` returns, a target's beside the
        // gateway it is served by ([`agentcore_gateway_target_identity`]). The suffix each of
        // those identifiers carries is that service's, so no naming rule could compute one.
        // (An `AWS::BedrockAgentCore::WorkloadIdentity` is NOT one of them: "Ref returns the
        // name", which the declaration states and the identity is created under.)
        || agentcore_identity_is_assigned(resource_type)
        // An Amazon Bedrock SESSION is one more: `CreateSession` takes no identifier for the
        // session — the declaration states the encryption key, the metadata and the tags — and
        // answers the `sessionId` the Bedrock Agent runtime drew for it (a uuid) with the
        // `session/<uuid>` ARN built around it, which is the ARN that type's `Ref` returns and
        // one of the two forms every call on a session takes as its `sessionIdentifier`. No
        // name CloudFormation decides is either, so the identity in force is the one that
        // service answered.
        || resource_type == BEDROCK_SESSION
        // The rest of Amazon Bedrock's own control-plane estate is five more: a guardrail's
        // immutable VERSION, whose identity is the guardrail's id together with the number
        // that service allocated for the cut ([`bedrock_guardrail_version_identity`]); the
        // account's ENFORCED guardrail configuration, identified by the `configId` its put
        // minted; an AUTOMATED REASONING POLICY, by the `policyArn` built around the
        // twelve-character id that service drew; one of its VERSIONS, by that ARN with the
        // number of the cut after it; and an INTELLIGENT PROMPT ROUTER, by the
        // `promptRouterArn` its create minted. No name CloudFormation decides is any of them,
        // so the identity in force for each is the one that service answered. (A RESOURCE
        // POLICY is NOT one of them: Amazon Bedrock mints no identifier for a document
        // attached to another resource, so the `ResourceArn` the declaration states is the
        // identity.)
        || resource_type == BEDROCK_GUARDRAIL_VERSION
        || resource_type == BEDROCK_ENFORCED_GUARDRAIL_CONFIGURATION
        || resource_type == BEDROCK_AUTOMATED_REASONING_POLICY
        || resource_type == BEDROCK_AUTOMATED_REASONING_POLICY_VERSION
        || resource_type == BEDROCK_INTELLIGENT_PROMPT_ROUTER
        // An APPLICATION INFERENCE PROFILE is one more: `CreateInferenceProfile` takes the
        // profile's name and its model source and takes no identifier for it, answering the
        // `inferenceProfileArn` Amazon Bedrock minted — whose resource segment carries an id of
        // that service's own (`InferenceProfileId`: `^[a-zA-Z0-9-:.]+$`) — which is the ARN that
        // type's `Ref` returns and one of the two forms every call on a profile takes as its
        // `inferenceProfileIdentifier`. No name CloudFormation decides is either, so the
        // identity in force is the one that service answered.
        || resource_type == BEDROCK_APPLICATION_INFERENCE_PROFILE
        // The three Amazon Bedrock DATA AUTOMATION types are three more: none of their creates
        // takes an identifier for the resource — each takes the name the declaration states —
        // and each answers the ARN that service minted, whose resource segment carries 12 to 36
        // characters of `[a-zA-Z0-9-]` it drew. That ARN is what every call on the resource
        // takes and what the type's `Ref` returns, so no name CloudFormation decides is the
        // identity and the one in force is what that service answered.
        || resource_type == BEDROCK_BLUEPRINT
        || resource_type == BEDROCK_DATA_AUTOMATION_PROJECT
        || resource_type == BEDROCK_DATA_AUTOMATION_LIBRARY
        // An Amazon Braket SPENDING LIMIT is one more: `CreateSpendingLimit` takes no
        // identifier for the limit — the declaration states the device, the amount and the
        // period — and answers the `spendingLimitArn` that service minted, whose resource
        // path carries a uuid of its own, so the identifier in force is the one it answered.
        // That ARN is also what every call on a limit takes (`UpdateSpendingLimit` and
        // `DeleteSpendingLimit` each address one by it).
        || resource_type == BRAKET_SPENDING_LIMIT
        // An Amazon CloudWatch investigations INVESTIGATION GROUP is one more:
        // `CreateInvestigationGroup` takes no identifier for the group — the declaration
        // states its name, the role it gathers data as and its configuration — and answers the
        // `arn` that service minted, whose resource path carries sixteen characters it drew.
        // That ARN is what the type's `Ref` returns and the `identifier` every later call on
        // the group takes, so the identity in force is the one it answered.
        || resource_type == AIOPS_INVESTIGATION_GROUP
        // An Amazon EMR Serverless APPLICATION is one more: `CreateApplication` takes the name the
        // application is called by, the release it runs and its engine type and no identifier at
        // all, answering the `applicationId` that service minted — a value whose own pattern
        // (`^[0-9a-z]+$`) no name CloudFormation computes need even be inside. That id is what the
        // type's `Ref` returns and the `applicationId` every later call on the application takes,
        // so the identity in force is the one it answered.
        || resource_type == emr_serverless_applications::EMRSERVERLESS_APPLICATION
        // An Amazon EMR on EKS VIRTUAL CLUSTER is one more: `CreateVirtualCluster` takes the name
        // the virtual cluster is called by and the container provider it registers a namespace of
        // and no identifier at all, answering the `id` that service minted — a value whose own
        // pattern (`^[0-9a-z]+$`) no name CloudFormation computes need even be inside. That id is
        // what the type's `Ref` returns and the `id` every later call on the virtual cluster
        // takes, so the identity in force is the one it answered.
        || resource_type
            == crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER
        // The JOB TEMPLATE and the SECURITY CONFIGURATION of that same control plane are two more:
        // neither create takes an identifier either, each answering the `id` it minted and the
        // `arn` it built around that id — and the ARN is what those types' `Ref` returns and what
        // addresses the resource, so the identity in force is the one it answered.
        || resource_type == crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE
        || resource_type
            == crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION
        // The Agent Registry REGISTRY and the RECORD inside one are two more: `CreateRegistry`
        // takes the registry's name and its configuration and no identifier at all, answering the
        // `registryArn` that service minted — whose resource path carries the 12-to-16 character
        // `RegistryId` it assigned — and `CreateRegistryRecord` answers the `recordArn` nesting
        // the 12-character record id under that registry's path. Each ARN is what the type's
        // `Ref` returns and one of the two forms every identifier member of that service accepts,
        // so no name CloudFormation decides is either and the identity in force is the one it
        // answered.
        || resource_type
            == crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY
        || resource_type
            == crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY_RECORD
        // The DevOps Agent AGENT SPACE and the ASSOCIATION inside one are two more:
        // `CreateAgentSpace` takes the space's name, description and locale and no identifier at
        // all, answering the `agentSpaceId` that service assigned, and `AssociateService` takes
        // the space and the service id and answers the `associationId` it assigned. Each is the
        // handle every later call of that service on the resource takes, so no name
        // CloudFormation decides is either and the identity in force is the one it answered. (The
        // PRIVATE CONNECTION is not here: its create takes the `name` the declaration states —
        // "Unique name for this Private Connection within the account" — and every call
        // addresses a connection by that name.)
        || resource_type
            == crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_AGENT_SPACE
        || resource_type
            == crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION
        // The Amazon Kinesis Data Streams CHANNEL and registered CONSUMER are two more:
        // `CreateChannel` and `RegisterStreamConsumer` each take the name the declaration
        // states and answer the ARN that service minted — a consumer's carrying the instant of
        // the registration — which is what the type's `Ref` returns and the handle every later
        // call on the resource takes. No name CloudFormation decides is either, so the identity
        // in force is the one that service answered. (The data STREAM is not here: its `Ref`
        // returns the stream name, which is what every Kinesis call addresses a stream by.)
        || resource_type == KINESIS_CHANNEL
        || resource_type == KINESIS_STREAM_CONSUMER
        // An `AWS::ElasticLoadBalancingV2::TrustStoreRevocation` is one more, for the reason its
        // own module records ([`crate::state::provisioning::elbv2_trust_store_revocation`]): the
        // resource is ONE revocation file of a trust store, Elastic Load Balancing MINTS the
        // `RevocationId` every call about one takes, and the type declares no name at all — so the
        // identity in force is the pair that service answered rather than anything a naming rule
        // could compute.
        || resource_type
            == crate::state::provisioning::elbv2_trust_store_revocation::ELB_TRUST_STORE_REVOCATION
        // The two Amazon GameLift Servers types are two more: neither `CreateBuild` nor
        // `CreateScript` takes an identifier for the resource — a template declares the
        // name, the runtime and the Amazon S3 storage location the code is shipped from —
        // and each answers the `build-…`/`script-…` id that service drew, which is what the
        // type's `Ref` returns and the handle every later call on a build or a script takes.
        // No name CloudFormation decides is either, so the identity in force is the one that
        // service answered.
        || resource_type == GAMELIFT_BUILD
        || resource_type == GAMELIFT_SCRIPT
        // An Amazon GameLift Servers ALIAS and FLEET are two more: neither `CreateAlias` nor
        // `CreateFleet` takes an identifier for the resource — a template declares an alias's
        // name and routing strategy, and a fleet's name, compute type and locations — and
        // each answers the `alias-…`/`fleet-…` id that service drew, which is what the type's
        // `Ref` returns and the handle every later call on an alias or a fleet takes. No name
        // CloudFormation decides is either ("Alias names do not need to be unique", "Fleet
        // names do not need to be unique"), so the identity in force is the one that service
        // answered. (The other four `AWS::GameLift::*` estate types are not here: each is
        // named by its own declaration, and that name is what the owning service keys it by.)
        || resource_type == GAMELIFT_ALIAS
        || resource_type == GAMELIFT_FLEET
        // The four AWS END USER MESSAGING SMS AND VOICE types whose identity that service
        // assigns are four more: none of their creates takes an identifier for the resource
        // — a template declares a protect configuration's deletion protection, an RCS
        // agent's opt-out list, a registration's type and an attachment's document — and
        // each answers the identifier it drew (a `ProtectConfigurationId`, an `RcsAgentId`,
        // a `RegistrationId`, a `RegistrationAttachmentId`), which is what that type's `Ref`
        // returns and the handle every later call on the resource takes. No name
        // CloudFormation decides is any of them, so the identity in force is the one that
        // service answered. (Its CONFIGURATION SET and OPT-OUT LIST are not here: each is
        // named by the declaration, and that name is what the owning service keys it by.)
        || resource_type == SMSVOICE_PROTECT_CONFIGURATION
        || resource_type == SMSVOICE_RCS_AGENT
        || resource_type == SMSVOICE_REGISTRATION
        || resource_type == SMSVOICE_REGISTRATION_ATTACHMENT
        // The two AWS HEALTHLAKE types are two more: neither create takes an identifier for
        // the resource — a template declares a data store's name and FHIR release version,
        // and a profile's name, source format and initial content — and each answers the
        // identifier HealthLake minted (a `DatastoreId`, a `ProfileId` of the form
        // `^[a-f0-9]{32}$`). The data store's `Ref` returns that id and the profile's the ARN
        // built around its own, and every HealthLake call on either addresses it by one of
        // them, so no name CloudFormation decides is the identity and the one in force is what
        // that service answered.
        || resource_type == HEALTHLAKE_FHIR_DATASTORE
        || resource_type == HEALTHLAKE_DATA_TRANSFORMATION_PROFILE
        // An AWS HEALTHIMAGING data store is one more: `CreateDatastore` takes the store's
        // NAME and no identifier at all, and answers the `datastoreId` that service minted
        // (`^[0-9a-z]{32}$`). That id is what the type's `Ref` returns and the handle every
        // later call on a store takes — `GetDatastore`, `DeleteDatastore` and every image-set
        // call address one by it — and no name CloudFormation decides is such an id, so the
        // identity in force is the one that service answered.
        || resource_type
            == crate::state::provisioner::health_imaging_datastores::HEALTH_IMAGING_DATASTORE
        // The five AMAZON SES MAIL MANAGER types are five more: none of their creates takes
        // an identifier for the resource — a template declares an address list's name, an
        // archive's name and retention, a relay's destination and authentication, a rule
        // set's rules and a traffic policy's statements — and each create answers the
        // identifier Mail Manager minted (an `AddressListId`, an `ArchiveId`, a `RelayId`, a
        // `RuleSetId`, a `TrafficPolicyId`). That identifier is what the type's `Ref` returns
        // and the handle every later call of that service on the resource takes, so no name
        // CloudFormation decides is the identity and the one in force is what that service
        // answered.
        || resource_type == SES_MAILMANAGER_ADDRESS_LIST
        || resource_type == SES_MAILMANAGER_ARCHIVE
        || resource_type == SES_MAILMANAGER_RELAY
        || resource_type == SES_MAILMANAGER_RULE_SET
        || resource_type == SES_MAILMANAGER_TRAFFIC_POLICY
        // The five AMAZON IVS REAL-TIME types are five more: none of their creates takes an
        // ARN or an id for the resource — a template declares an encoder configuration's
        // video settings, a public key's material, a stage's recording configuration, an
        // ingest configuration's protocol and a storage configuration's bucket — and each
        // create answers the ARN that service minted (an `EncoderConfigurationArn`, a
        // `PublicKeyArn`, a `StageArn`, an `IngestConfigurationArn`, a
        // `StorageConfigurationArn`). That ARN is what the type's `Ref` returns and the
        // handle every later call of that service on the resource takes, so no name
        // CloudFormation decides is the identity and the one in force is what that service
        // answered.
        || resource_type == IVS_ENCODER_CONFIGURATION
        || resource_type == IVS_PUBLIC_KEY
        || resource_type == IVS_STAGE
        || resource_type == IVS_INGEST_CONFIGURATION
        || resource_type == IVS_STORAGE_CONFIGURATION
        // The five AMAZON IVS LOW-LATENCY types are five more, for the same reason: none of
        // their creates takes an ARN or an id for the resource — a template declares a
        // channel's latency and type, a stream key's channel, a playback key pair's material,
        // a recording configuration's destination and a playback restriction policy's allowed
        // countries and origins — and each create answers the ARN that service minted (a
        // `ChannelArn`, a `StreamKeyArn`, a `PlaybackKeyPairArn`, a
        // `RecordingConfigurationArn`, a `PlaybackRestrictionPolicyArn`). That ARN is what the
        // type's `Ref` returns and the handle every later call of that service on the resource
        // takes.
        || resource_type == IVS_CHANNEL
        || resource_type == IVS_STREAM_KEY
        || resource_type == IVS_PLAYBACK_KEY_PAIR
        || resource_type == IVS_RECORDING_CONFIGURATION
        || resource_type == IVS_PLAYBACK_RESTRICTION_POLICY
        // The two AMAZON IVS CHAT types are two more: neither create takes an ARN or an id for
        // the resource — a template declares a room's message limits and review handler and a
        // logging configuration's destination — and each create answers the ARN that service
        // minted (a `RoomArn`, a `LoggingConfigurationArn`) with the id inside it. That ARN is
        // what the type's `Ref` returns and the `identifier` every later call of that service
        // on the resource takes, so no name CloudFormation decides is the identity and the one
        // in force is what that service answered.
        || resource_type == IVSCHAT_ROOM
        || resource_type == IVSCHAT_LOGGING_CONFIGURATION
        // The two Amazon VPC LATTICE types are two more: `CreateServiceNetwork` takes the
        // network's name and answers the `sn-` id it drew with the ARN built around it, and
        // `CreateAccessLogSubscription` takes no identifier at all and answers the `als-` id
        // it drew with its own ARN. Either type's `Ref` returns that ARN, and the id inside it
        // is what every call of that service on the resource takes, so no name CloudFormation
        // decides is either and the identity in force is the one that service answered.
        || resource_type == VPCLATTICE_SERVICE_NETWORK
        || resource_type == VPCLATTICE_ACCESS_LOG_SUBSCRIPTION
        // The four RESOURCE-ACCESS types of that service are four more, for the same reason:
        // a template declares a gateway's name, a configuration's definition and an
        // association's two sides, and each create answers the id it drew (`rgw-`, `rcfg-`,
        // `snra-`, `snva-`) with the ARN built around it, which is what that type's `Ref`
        // returns and the handle every later call on the resource takes.
        || resource_type == VPCLATTICE_RESOURCE_GATEWAY
        || resource_type == VPCLATTICE_RESOURCE_CONFIGURATION
        || resource_type == VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION
        || resource_type == VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION
        // The two AWS DIRECT CONNECT types are two more: neither create takes an identifier
        // for the resource — a template declares a gateway's name and Amazon-side ASN, and a
        // group's name and intended resiliency model — and each answers the identifier that
        // service drew (an opaque `directConnectGatewayId`, a `resiliencyGroupId` of the form
        // `^(dxrg|DXRG)-[0-9a-zA-Z]{17}$`) with the ARN built around it. That ARN is what
        // either type's `Ref` returns, and the id inside it is what every Direct Connect call
        // on the resource takes, so no name CloudFormation decides is either and the identity
        // in force is the one that service answered.
        || resource_type == DIRECT_CONNECT_GATEWAY
        || resource_type == DIRECT_CONNECT_RESILIENCY_GROUP
        // The two DIRECTORY SERVICE directory types are two more: neither `CreateMicrosoftAD`
        // nor `CreateDirectory` takes an identifier — a declaration states the directory's
        // fully qualified name, its administrator password and the subnets its servers go in —
        // and each answers the `DirectoryId` that service minted (`^d-[0-9a-f]{10}$`), which
        // is what "Ref returns the directory ID" publishes and the handle every operation on
        // a directory takes. The `Name` a declaration states is the DNS name the directory
        // answers for, which no call of that service accepts as a directory id, so the
        // identity in force is the one that service answered.
        || resource_type == DIRECTORY_SERVICE_MICROSOFT_AD
        || resource_type == DIRECTORY_SERVICE_SIMPLE_AD
        // The two Billing and Cost Management Dashboards types are two more: neither
        // `CreateDashboard` nor `CreateScheduledReport` takes an identifier — a template
        // declares a dashboard's widgets and a report's schedule — and each answers the
        // `arn` that service minted, whose resource segment carries a 32-character
        // hexadecimal id of its own that no name CloudFormation decides is. That ARN is what
        // either type's `Ref` returns and the handle every call on the resource takes, so the
        // identity in force is the one that service answered.
        || resource_type == BCM_DASHBOARD
        || resource_type == BCM_SCHEDULED_REPORT
        // An Application Signals INSTRUMENTATION CONFIG is one more:
        // `CreateInstrumentationConfiguration` takes no identifier for the configuration — the
        // declaration states the service, the environment, the signal type and the code
        // location — and answers the `LocationHash` it computed from that location (16 lowercase
        // hexadecimal characters, which no name CloudFormation decides is) beside the ARN it
        // minted around it. That hash is the last part of this type's own primary identifier
        // ([`APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_IDENTITY`]), and the ARN the type
        // publishes beside it, so the identity in force is the one that service answered. (A
        // SERVICE LEVEL OBJECTIVE is NOT one of them: its ARN carries the objective's own name,
        // which the naming rules compute; nor is a GROUPING CONFIGURATION, whose identity is the
        // account the configuration belongs to.)
        || resource_type == APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG
        // A CLEAN ROOMS ML training dataset is one more: `CreateTrainingDataset` takes no
        // identifier for the dataset — the declaration states its name, the role that reads
        // the data and the datasets themselves — and answers the `trainingDatasetArn` that
        // service minted, whose resource path carries an identifier of its own. That ARN is
        // what "Ref returns the training dataset ARN" publishes and what `GetTrainingDataset`
        // and `DeleteTrainingDataset` each address a dataset by, and no name CloudFormation
        // decides is such an ARN, so the identity in force is the one that service answered.
        || resource_type == CLEANROOMSML_TRAINING_DATASET
        // The four CLEAN ROOMS / CLEAN ROOMS ML estate types are four more. Neither
        // `CreateCollaboration` nor `CreateMembership` takes an identifier — a template
        // declares the collaboration's members and log settings, and the collaboration a
        // membership joins — and each answers a record carrying the `id` Clean Rooms minted,
        // a uuid that no name CloudFormation decides is and the handle every call on the
        // resource takes. `CreateConfiguredModelAlgorithm` and
        // `CreateConfiguredModelAlgorithmAssociation` take none either, and each answers the
        // ARN Clean Rooms ML minted, whose resource path carries an identifier of its own —
        // the position a training dataset's ARN is in. So for all four the identity in force
        // is the one that service answered.
        || resource_type == cleanrooms_estate::CLEANROOMS_COLLABORATION
        || resource_type == cleanrooms_estate::CLEANROOMS_MEMBERSHIP
        || resource_type == cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM
        || resource_type
            == cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION
        // The four CLEAN ROOMS collaboration-content types are four more, for the same reason:
        // no create of a configured table, of an association, of an analysis template or of a
        // privacy budget template takes an identifier — a template declares the table's columns
        // and reference, the association's alias and role, the analysis itself, or the budget's
        // parameters — and each answers a record carrying the `id` Clean Rooms minted, a uuid
        // that no name CloudFormation decides is and the handle every call on the resource
        // takes. So for all four the identity in force is the one that service answered.
        || resource_type == cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE
        || resource_type == cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION
        || resource_type == cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE
        || resource_type == cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE
        // A QUICK SETUP configuration manager is one more: `CreateConfigurationManager` takes
        // no identifier for the manager — the declaration states its name, its description and
        // the definitions it deploys — and answers the `ManagerArn` that service minted, whose
        // resource path carries a uuid of its own. That ARN is what "Ref returns the
        // ManagerArn" publishes and what `GetConfigurationManager`,
        // `UpdateConfigurationManager` and `DeleteConfigurationManager` each address a manager
        // by, and no name CloudFormation decides is such an ARN, so the identity in force is
        // the one that service answered.
        || resource_type == SSM_QUICKSETUP_CONFIGURATION_MANAGER
        // A CLOUDHSM cluster is one more: `CreateCluster` takes no identifier for the cluster —
        // the declaration states the subnets it goes in, the HSM type it will hold and the mode
        // it runs in — and answers the `ClusterId` that service minted
        // (`^cluster-[2-7a-zA-Z]{11,16}$`), which is the handle every operation on a cluster
        // takes and what the ARN this type's `Ref` returns carries. No name CloudFormation
        // decides satisfies that pattern, so the identity in force is the one that service
        // answered.
        || resource_type == CLOUDHSM_CLUSTER
        // A RECYCLE BIN retention rule is one more: `CreateRule` takes no identifier for the
        // rule — the declaration states what to retain and for how long — and answers the
        // `Identifier` that service minted (`^[0-9a-zA-Z]{11}$`) with the `RuleArn` built
        // around it, which is what "Ref returns the rule ARN" publishes and what `GetRule`,
        // `UpdateRule` and `DeleteRule` each address a rule by. A name CloudFormation decides
        // satisfies neither, so the identity in force is the one that service answered.
        || resource_type == RBIN_RULE
        // The two named RAM resources are two more: `CreateResourceShare` takes no identifier
        // for the share — the declaration states its name, what it shares and with whom — and
        // answers the `resourceShareArn` that service minted, whose resource path carries a
        // uuid of its own, while `CreatePermission` answers the `permission/<name>` ARN RAM
        // built in the Region the call was made in. Each is what that type's `Ref` returns and
        // what every later call of that service on the resource takes, and no name
        // CloudFormation decides is either, so the identity in force is the one that service
        // answered. (An `AWS::RAM::PermissionAssociation` is NOT one of them: RAM mints no
        // identifier for an attachment, so every part of its identity is a value its own
        // declaration states and [`composite_identity`] computes it.)
        || resource_type == crate::state::provisioner::ram_resource_sharing::RAM_RESOURCE_SHARE
        || resource_type == crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION
        // An AMAZON DATA LIFECYCLE MANAGER lifecycle policy is one more:
        // `CreateLifecyclePolicy` takes no identifier for the policy — the declaration states the
        // role it runs under, its activation state and the configuration it runs — and answers
        // the `PolicyId` that service minted (`^policy-[a-f0-9]+$`), which is what "Ref returns
        // the policy id" publishes and what `GetLifecyclePolicy`, `UpdateLifecyclePolicy` and
        // `DeleteLifecyclePolicy` each address a policy by. A name CloudFormation decides
        // satisfies that pattern for no template, so the identity in force is the one that
        // service answered.
        || resource_type == DLM_LIFECYCLE_POLICY
        // An AWS HEALTHOMICS run group is one more: `CreateRunGroup` takes no identifier for the
        // group — the declaration states its name and the four caps it enforces — and answers
        // the `id` that service minted (a `RunGroupId`, `^[0-9]+$`), which is what "Ref returns
        // the run group id" publishes and what `GetRunGroup`, `UpdateRunGroup` and
        // `DeleteRunGroup` each address a group by. A name CloudFormation decides is no such
        // id, so the identity in force is the one that service answered.
        || resource_type == OMICS_RUN_GROUP
        // The other five `AWS::Omics::*` types this emulator provisions are five more: no
        // `CreateReferenceStore`, `CreateSequenceStore`, `CreateRunCache`, `CreateWorkflow` or
        // `CreateWorkflowVersion` takes an identifier for the resource — each declaration states
        // its name and its configuration — and each answers the identity that service assigned: a
        // store's `id` (`^[0-9]+$`, @length 10..36), a workflow's `id` (`^[0-9]+$`), or the ARN it
        // built for a run cache and for a version, whose resource path carries the workflow and
        // the version it names. Each is what that type's `Ref` returns and what every later call
        // of that service on the resource takes, and no name CloudFormation decides is one of
        // them, so the identity in force is the one that service answered.
        || crate::state::provisioner::omics_resources::omics_resource_of(resource_type).is_some()
        // The RESILIENCE HUB V2 policy, service and system are three more: none of
        // `CreatePolicy`, `CreateService` and `CreateSystem` takes an identifier for the
        // resource — the declaration states its name and its configuration — and each answers
        // the ARN that control plane minted, whose resource path carries a uuid or a short
        // opaque id of that service's own. That ARN is what the type's `Ref` returns and what
        // every later call of that service on the resource takes, and no name CloudFormation
        // decides is such an ARN, so the identity in force is the one that service answered.
        // (The two CHILDREN are not here: their identity is the pair
        // [`composite_identity_properties`] records, whose minted half the deployment takes
        // from what the create answered.)
        || resource_type == resiliencehubv2::RESILIENCEHUBV2_POLICY
        || resource_type == resiliencehubv2::RESILIENCEHUBV2_SERVICE
        || resource_type == resiliencehubv2::RESILIENCEHUBV2_SYSTEM
        // The three SECURITY HUB V2 resources are three more: `EnableSecurityHubV2` takes no
        // identifier at all and answers the `HubV2Arn` of the one subscription the account
        // holds in the Region, and neither `CreateAggregatorV2` nor `CreateAutomationRuleV2`
        // takes an identifier either — each answers the ARN that service minted, whose
        // resource path carries an id of its own. That ARN is what the type's `Ref` returns
        // and what every later call of that service on the resource takes, and no name
        // CloudFormation decides is such an ARN, so the identity in force is the one that
        // service answered.
        || resource_type == securityhub_v2::SECURITYHUB_HUB_V2
        || resource_type == securityhub_v2::SECURITYHUB_AGGREGATOR_V2
        || resource_type == securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2
        // The four AWS NETWORK SECURITY MANAGER entities are four more: `CreateRule`,
        // `CreateTemplate`, `CreatePolicy` and `CreateScope` each take the entity's NAME and
        // no identifier at all, and each answers the `…Id` that service minted
        // (`^[a-z0-9]{1,64}$`) with the ARN built around it — the value that type's `Ref`
        // returns and the `…Identifier` every later call on the entity takes, which is what
        // its ARN member's own `resourceIdentifier` says. No name CloudFormation decides is
        // such an ARN, so the identity in force is the one that service answered.
        || resource_type == NETWORK_SECURITY_MANAGER_RULE
        || resource_type == NETWORK_SECURITY_MANAGER_TEMPLATE
        || resource_type == NETWORK_SECURITY_MANAGER_POLICY
        || resource_type == NETWORK_SECURITY_MANAGER_SCOPE
        // A BACKUP GATEWAY hypervisor is one more: `ImportHypervisorConfiguration` takes no
        // identifier for the hypervisor — the declaration states the host, the name and the
        // credentials — and answers the `HypervisorArn` that service minted, which is what
        // "Ref returns the hypervisor ARN" publishes and what `GetHypervisor`,
        // `UpdateHypervisor`, `DeleteHypervisor` and `AssociateGatewayToServer` each address
        // one by. A name CloudFormation decides is no such ARN, so the identity in force is
        // the one that service answered.
        || resource_type == BACKUP_GATEWAY_HYPERVISOR
        // An IoT CORE DEVICE ADVISOR suite definition is one more: `CreateSuiteDefinition`
        // takes no identifier for the suite — the declaration states the suite's configuration
        // and its tags — and answers the `suiteDefinitionId` that service drew (a `UUID`,
        // `@length 12..36`) with the `suitedefinition/<id>` ARN built around it. That id is
        // what "Ref returns the suite definition id" publishes and what `GetSuiteDefinition`,
        // `UpdateSuiteDefinition` and `DeleteSuiteDefinition` each address one by, and no name
        // CloudFormation decides is such a uuid, so the identity in force is the one that
        // service answered.
        || resource_type == IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION
        // An IoT SITEWISE asset model is one more: `CreateAssetModel` takes no identifier for
        // the model — the declaration states its name, its property definitions, its
        // hierarchies and its composite models — and answers the `assetModelId` that service
        // drew (an `ID`, a version-4 `UUID`) with the `asset-model/<id>` ARN built around it.
        // That id is what "Ref returns the asset model id" publishes and what
        // `DescribeAssetModel`, `UpdateAssetModel` and `DeleteAssetModel` each address one by,
        // and no name CloudFormation decides is such a uuid, so the identity in force is the
        // one that service answered.
        || resource_type == IOTSITEWISE_ASSET_MODEL
        // A NEPTUNE ANALYTICS graph and a snapshot of one are two more: `CreateGraph` takes
        // the graph's NAME and `CreateGraphSnapshot` the snapshot's, neither takes an
        // identifier, and each answers the id that service minted — `^g-[a-z0-9]{10}$` for a
        // graph and `^gs-[a-z0-9]{10}$` for a snapshot, which is what each type's `Ref`
        // returns and what every call on the resource takes as its `graphIdentifier` /
        // `snapshotIdentifier`. Neither modelled name can satisfy those patterns (both
        // exclude the id prefix by a negative lookahead), so the identity in force is the one
        // that service answered.
        || resource_type == NEPTUNE_GRAPH_GRAPH
        || resource_type == NEPTUNE_GRAPH_GRAPH_SNAPSHOT
        // An AMAZON DETECTIVE behavior graph is one more: `CreateGraph` takes no identifier at
        // all — its one member is the tag map — and answers the `GraphArn` that service drew,
        // whose resource field is `graph:` followed by thirty-two hexadecimal characters
        // (`GraphArn`:
        // `^arn:aws[-\w]{0,10}?:detective:[-\w]{2,20}?:\d{12}?:graph:[abcdef\d]{32}?$`). That
        // ARN is what "Ref returns the ARN of the behavior graph" publishes and what every
        // later call on a graph takes as its `GraphArn`, and no name CloudFormation decides is
        // such an ARN, so the identity in force is the one that service answered.
        || resource_type == DETECTIVE_GRAPH
        // An AWS DEADLINE CLOUD LICENCE ENDPOINT is one more: `CreateLicenseEndpoint` takes the
        // VPC, the subnets and the security groups the endpoint is placed in and no identifier
        // at all, and answers the `licenseEndpointId` that service minted
        // (`^le-[0-9a-f]{32}$`) with the `license-endpoint/<id>` ARN built around it. That ARN
        // is what the type's `Ref` returns and what its own `Arn` attribute carries, and the
        // type declares no name a rule could compute an identifier from, so the identity in
        // force is the one that service answered.
        || resource_type == deadline_resources::DEADLINE_LICENSE_ENDPOINT
        // ...and so is the METERED PRODUCT of one: the type's `Ref` returns the ARN the binding
        // is addressed by, which carries the licence endpoint's own minted id, so no name
        // CloudFormation decides is that ARN either.
        || resource_type == deadline_resources::DEADLINE_METERED_PRODUCT
        // The two IAM IDENTITY CENTER identity-store types are two more: `CreateGroup` takes
        // the group's display name and `CreateGroupMembership` the group and the member it
        // binds, neither takes an identifier, and each answers the `ResourceId` the store drew
        // (`^(arn:aws[a-z-]*:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)…`, an
        // 8-4-4-4-12 hexadecimal value). That id is what "Ref returns the GroupId" and "Ref
        // returns the MembershipId" publish and what every later call of that API on the
        // resource takes, and no name CloudFormation decides is such a value, so the identity
        // in force is the one that service answered.
        || resource_type == IDENTITYSTORE_GROUP
        || resource_type == IDENTITYSTORE_GROUP_MEMBERSHIP
        // The two AMAZON INSPECTOR types are two more: neither `CreateFilter` nor
        // `CreateCodeSecurityScanConfiguration` takes an identifier — a declaration states the
        // filter's name, criteria and action, or the configuration's name, level and settings —
        // and each answers the ARN that service minted, whose last segment is an identifier of
        // its own (a filter's `owner/<owner>/filter/<id>`, and a configuration's
        // `codesecurity-configuration/[a-f0-9-]{36}`). That ARN is what either type's `Ref`
        // returns and the handle every later Amazon Inspector call on the resource takes, and
        // no name CloudFormation decides is such an ARN, so the identity in force is the one
        // that service answered.
        || resource_type == crate::state::provisioner::inspectorv2_resources::INSPECTORV2_FILTER
        || resource_type
            == crate::state::provisioner::inspectorv2_resources::INSPECTORV2_CODE_SECURITY_SCAN_CONFIGURATION
        // An ARC REGION SWITCH plan is one more: `CreatePlan` takes the plan's `name` and no
        // identifier at all, and answers the `arn` that service minted, whose resource field is
        // `plan/<name>:<suffix>` — the six-character suffix being that service's own
        // (`PlanArn`:
        // `^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/(…):([a-z0-9]{6})$`). That ARN
        // is what the type's `Ref` returns and what every later call on a plan takes as its
        // `arn`, and no name CloudFormation decides carries that suffix, so the identity in
        // force is the one that service answered.
        || resource_type
            == crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN
        // The two AWS CODECONNECTIONS types are two more: `CreateConnection` takes the
        // connection's `ConnectionName` and `CreateHost` the host's `Name`, neither taking an
        // identifier, and each answers the ARN that service minted — whose resource field
        // carries an id of its own (`connection/[\w\-]+`, `host/.+`). That ARN is what either
        // type's `Ref` returns and the handle every later call of that service on the resource
        // takes, and no name CloudFormation decides is such an ARN, so the identity in force is
        // the one that service answered.
        || resource_type
            == crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION
        || resource_type == crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST
        // ...and so is the connection of that API's EARLIER endpoint, whose ARN that endpoint
        // mints the same way.
        || resource_type
            == crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION
        // The four Amazon Personalize types this emulator provisions are four more: each type's
        // `Ref` returns the resource's ARN, every call of that service on one takes that ARN as
        // its one required member (`DescribeDatasetGroup$datasetGroupArn`,
        // `DeleteSchema$schemaArn`, `DescribeDataset$datasetArn`,
        // `DeleteEventTracker$eventTrackerArn`), and each create is what MINTS it around the
        // resource's place in that service rather than around the declared name alone — a
        // DATASET's is its GROUP's name and its TYPE, neither of them the dataset's own name.
        // So the identity in force is the one that service answered, and the NAME a declaration
        // states is only what the resource is created under, which is why it stays each type's
        // name property.
        || resource_type
            == crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET_GROUP
        || resource_type == crate::state::provisioner::personalize_resources::PERSONALIZE_SCHEMA
        || resource_type == crate::state::provisioner::personalize_resources::PERSONALIZE_DATASET
        || resource_type
            == crate::state::provisioner::personalize_resources::PERSONALIZE_EVENT_TRACKER
        // An AMAZON APPINTEGRATIONS data integration is one more: `CreateDataIntegration` takes
        // the integration's NAME and no identifier at all, and answers the `Id` that service
        // minted (a `UUID`) with the `Arn` built around it — that `Id` being the type's primary
        // identifier, which its `Ref` returns, and one of the two forms every later call's
        // `Identifier` takes. No name CloudFormation decides is such a `UUID`, so the identity
        // in force is the one that service answered.
        || resource_type
            == appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION
        // An AMAZON APPINTEGRATIONS application is one more: `CreateApplication` takes the
        // application's NAME and NAMESPACE and no identifier at all, and answers the `Arn` that
        // service minted around the `Id` it assigned (a `UUID`) — that ARN being the type's
        // primary identifier, which its `Ref` returns, and the `Arn` every later call on the
        // application takes. No name CloudFormation decides carries such a `UUID`, so the
        // identity in force is the one that service answered. (An EVENT INTEGRATION is NOT one
        // of them: every call of that service on one takes the integration's own `Name`, which
        // is what its `Ref` returns.)
        || resource_type == appintegrations_resources::APPINTEGRATIONS_APPLICATION
        // The three Amplify UI Builder entities are three more: each create takes the app and
        // the environment as its URI labels and the entity's NAME in its payload, takes no
        // identifier at all, and answers the `Uuid` that service assigned — the `id` of the
        // type's own resource shape, which `GetComponent`, `UpdateForm`, `DeleteTheme` and
        // every other call on one is addressed by. A name no such call takes could not stand
        // in for it, so the identifier in force is the one that service answered.
        || resource_type == AMPLIFYUIBUILDER_COMPONENT
        || resource_type == AMPLIFYUIBUILDER_FORM
        || resource_type == AMPLIFYUIBUILDER_THEME
        // An AWS Amplify APP is one more: `CreateApp` takes the app's NAME and no identifier,
        // and answers the `appId` that service minted (`^d[a-z0-9]+$`) with the ARN built
        // around it — which is what that type's `Ref` returns and what every Amplify call on
        // an app, and on everything hanging off one, takes. A name CloudFormation decides
        // satisfies neither, so the identity in force is the one that service answered.
        || resource_type == AMPLIFY_APP
        // An AWS Amplify BRANCH is one more: `CreateBranch` takes the app as its URI label and
        // the branch's NAME in its payload, and answers the `branchArn` that service built —
        // the app's own ARN, around the `appId` it minted, with the branch's name appended —
        // which is what that type's `Ref` returns. No naming rule can compute an ARN carrying a
        // minted id, so the identity in force is the one that service answered.
        || resource_type == AMPLIFY_BRANCH
        // An Amazon EC2 VPC, a subnet of one and a security group of one are three more:
        // `CreateVpc`, `CreateSubnet` and `CreateSecurityGroup` take no identifier at all —
        // EC2 assigns each resource an id of its own published form — and "Ref returns the
        // ID of the VPC" / "Ref returns the subnet ID" / "Ref returns the ID of the security
        // group", so the identifier in force is the one that service answered. The `vpc-`/
        // `subnet-`/`sg-` value [`ec2_network_identity`] computes is the stand-in a
        // declaration is resolved against before any of them exists, which the deployment
        // then re-points at the id EC2 minted. (A security group's NAME is still
        // CloudFormation's — that is what the create is made under — which is why
        // [`declared_name_property`] names the property a declaration states it in.)
        || resource_type == EC2_VPC
        || resource_type == EC2_SUBNET
        || resource_type == EC2_SECURITY_GROUP
        // An Amazon EBS volume is a fourth: `CreateVolume` takes no identifier either — the
        // declaration states the volume's zone, size and type — Amazon EC2 assigns the
        // `vol-` id, and "Ref returns the volume ID", so the identifier in force is the one
        // that service answered.
        || resource_type == EC2_VOLUME
        // A CLIENT VPN ENDPOINT is one more: `CreateClientVpnEndpoint` takes no identifier
        // either — the declaration states the client address range, the certificates the
        // endpoint presents and the options it authenticates a client against — Amazon EC2
        // assigns the `cvpn-endpoint-` id, and "Ref returns the Client VPN endpoint ID", so
        // the identifier in force is the one that service answered the create with.
        || resource_type == crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_ENDPOINT
        // The VPC-NETWORK resources whose identifier Amazon EC2 ASSIGNS are in exactly the
        // same position as the VPC and the subnet above, and for the same reason: each of
        // their creates takes no identifier for the resource it makes and answers the id that
        // service minted, which is what the type's `Ref` returns — "Ref returns the ID of the
        // internet gateway" (`CreateInternetGateway`'s `internetGatewayId`), "Ref returns the
        // route table ID" (`CreateRouteTable`'s `routeTableId`), the subnet-route table
        // association's own id (`AssociateRouteTable`'s `associationId`), "Ref returns the ID
        // of the VPC endpoint" (`CreateVpcEndpoint`'s `vpcEndpointId`), the virtual private
        // gateway's id (`CreateVpnGateway`'s `vpnGatewayId`), "Ref returns the NAT gateway ID"
        // (`CreateNatGateway`'s `natGatewayId`) and, for an Elastic IP, the address
        // `AllocateAddress` allocated. None of them is a function of anything a template
        // declares — a route table and an internet gateway declare no name at all — so the
        // value [`ec2_network_identity`] computes is only the stand-in a declaration is
        // resolved against until the create answers, and a later deployment of the same
        // declaration carries the id in force forward instead of creating the resource all
        // over again.
        || resource_type == EC2_INTERNET_GATEWAY
        || resource_type == EC2_ROUTE_TABLE
        || resource_type == EC2_SUBNET_ROUTE_TABLE_ASSOCIATION
        || resource_type == EC2_VPC_ENDPOINT
        || resource_type == EC2_VPN_GATEWAY
        || resource_type == EC2_NAT_GATEWAY
        || resource_type == EC2_EIP
        // An elastic network INTERFACE is one more: `CreateNetworkInterface` takes the subnet
        // the interface goes in and no identifier for the interface itself, Amazon EC2 assigns
        // the `eni-` id, and "Ref returns the ID of the network interface" — so the identifier
        // in force is the one that service answered the create with.
        || resource_type == EC2_NETWORK_INTERFACE
        // A FLOW LOG is one more: `CreateFlowLogs` takes no identifier for the flow log it
        // turns on — the declaration states the resource to monitor, the traffic to capture and
        // where the records go — Amazon EC2 assigns the `fl-` id, and "Ref returns the Flow Log
        // ID", so the identifier in force is the one that service answered the create with
        // ([`crate::state::provisioning::ec2_flow_log`]).
        || resource_type == crate::state::provisioning::ec2_flow_log::EC2_FLOW_LOG
        // The network PLUMBING resources are in the same position: `CreateDhcpOptions`,
        // `CreateNetworkAcl`, `CreateCustomerGateway` and `CreateManagedPrefixList` take no
        // identifier for the resource they make, `ReplaceNetworkAclAssociation` answers the id
        // of the association it made, and each type's `Ref` returns that assigned id — "Ref
        // returns the DHCP options ID", "the ID of the network ACL", "the customer gateway ID",
        // "the prefix list ID" — so the identifier in force is the one that service answered
        // the call with ([`crate::state::provisioning::ec2_network_plumbing`]).
        || resource_type == EC2_DHCP_OPTIONS
        || resource_type == EC2_NETWORK_ACL
        || resource_type
            == crate::state::provisioning::ec2_network_plumbing::EC2_CUSTOMER_GATEWAY
        || resource_type == crate::state::provisioning::ec2_network_plumbing::EC2_PREFIX_LIST
        || resource_type
            == crate::state::provisioning::ec2_network_plumbing::EC2_SUBNET_NETWORK_ACL_ASSOCIATION
        // A Site-to-Site VPN CONNECTION is in the same position: `CreateVpnConnection` takes
        // no identifier for the connection it makes — the declaration states the two gateways
        // it runs between and the type of connection — Amazon EC2 mints the `vpn-` id, and
        // "Ref returns the VPN connection ID", so the identifier in force is the one that
        // service answered the create with
        // ([`crate::state::provisioning::ec2_vpn_connection`]).
        || resource_type == crate::state::provisioning::ec2_vpn_connection::EC2_VPN_CONNECTION
        // The three Amazon VPC IPAM types are in the same position: `CreateIpam`,
        // `CreateIpamScope` and `CreateIpamPool` take no identifier for the resource they
        // make and answer the `ipam-`/`ipam-scope-`/`ipam-pool-` id that service minted, which
        // is what each type's `Ref` returns — a declaration states the IPAM a scope is in and
        // the scope a pool is in, never an id of its own.
        || resource_type == EC2_IPAM
        || resource_type == EC2_IPAM_SCOPE
        || resource_type == EC2_IPAM_POOL
        // The TRANSIT GATEWAY types are in the same position, and for the plainest reason of
        // all: none of them has a name property at all. `CreateTransitGateway`,
        // `CreateTransitGatewayRouteTable` and `CreateTransitGatewayVpcAttachment` take no
        // identifier for the resource they make and answer the `tgw-`/`tgw-rtb-`/`tgw-attach-`
        // id that service minted, which is what each type's `Ref` returns — so the identifier
        // in force is the one that service answered, and the generated name CloudFormation
        // computes for a resource whose identity IS a name is no identifier any EC2 operation
        // taking a `TransitGatewayId` would accept
        // ([`crate::state::provisioning::ec2_transit_gateway`]).
        || resource_type == EC2_TRANSIT_GATEWAY
        || resource_type == EC2_TRANSIT_GATEWAY_ROUTE_TABLE
        || resource_type == EC2_TRANSIT_GATEWAY_ATTACHMENT
        || resource_type == EC2_TRANSIT_GATEWAY_VPC_ATTACHMENT
        // The two types that declare ONE security-group rule as a resource of its own are in
        // the same position: neither create takes an identifier for the rule — the declaration
        // states the group it is on and the permission it grants — Amazon EC2 mints the
        // `sgr-` id for the rule it added, and "Ref returns the ID of the security group
        // rule", so the identifier in force is the one that service answered the authorize
        // with and is what the revoke on the way out names the rule by.
        || resource_type == EC2_SECURITY_GROUP_INGRESS
        || resource_type == EC2_SECURITY_GROUP_EGRESS
        // A LAUNCH TEMPLATE is one more: `CreateLaunchTemplate` takes the template's NAME and
        // no identifier — Amazon EC2 assigns the `lt-` id — and "Ref returns the launch
        // template ID", so the identifier in force is the one that service answered the
        // create with, while the NAME a declaration states is what the template is created
        // under.
        || resource_type == EC2_LAUNCH_TEMPLATE
        // An INSTANCE is a fifth: `RunInstances` takes no identifier either — the declaration
        // states the AMI, the instance type and where the instance goes — Amazon EC2 assigns
        // the `i-` id, and "Ref returns the ID of the instance", so the identifier in force is
        // the one that service answered the launch with.
        || resource_type == EC2_INSTANCE
        // A SPOT FLEET REQUEST is a sixth: `RequestSpotFleet` takes no identifier either — the
        // declaration states the configuration the fleet is to hold capacity under — Amazon EC2
        // assigns the `sfr-` id, and "Ref returns the Spot Fleet request ID", so the identifier
        // in force is the one that service answered the request with.
        || resource_type == EC2_SPOT_FLEET
        // An Amazon SES receipt rule is one more, for the same reason read from the other
        // side: "Ref returns the receipt rule name", and a declaration states that name
        // inside the type's `Rule` property rather than through a name property of its own,
        // so the naming rules here cannot reach it. The create is what answers the name the
        // rule was created under, and the record keeps it — a re-deploy of the same template
        // then sees the rule the stack already has rather than one to create again.
        || resource_type == SES_RECEIPT_RULE
        // An AWS X-Ray sampling rule is one more, and in exactly that position: the rule's
        // identity is the `RuleARN` `CreateSamplingRule` minted, which a declaration never
        // states, and the NAME a declaration states lives inside that type's own
        // `SamplingRule` property rather than in a name property the naming rules here
        // could read. So the identifier in force is the one X-Ray answered with, and a
        // re-deploy of the same template carries it forward rather than replacing the rule.
        || resource_type == XRAY_SAMPLING_RULE
        // An AWS X-Ray GROUP is one more: "Ref returns the group ARN", and the ARN
        // `CreateGroup` minted ends in a value X-Ray draws per group beside the group's
        // name, so no naming rule here could compute it. The NAME a declaration states is
        // only what the group is created under, which is why it stays the type's name
        // property while the identifier in force is the one that service answered with.
        || resource_type == XRAY_GROUP
        // An AWS CodeBuild COMPUTE FLEET is one more: "Ref returns the fleet ARN", and that
        // ARN carries the `<name>:<id>` identifier CodeBuild draws per fleet (`Fleet$id`),
        // which no naming rule here could compute. The NAME a declaration states is only what
        // the fleet is created under, which is why it stays the type's name property while the
        // identifier in force is the one that service answered with — the position
        // [`XRAY_GROUP`] is in.
        || resource_type == crate::state::provisioner::codebuild_fleets::CODEBUILD_FLEET
        // A CodeArtifact PACKAGE GROUP is one more: "Ref returns the Amazon Resource Name
        // (ARN) of the package group", and that ARN's resource path carries the group's
        // PATTERN with every character an ARN does not hold literally escaped — a pattern
        // admits wildcards and sigils (`PackageGroupPattern` is only "no control or
        // whitespace characters"), so no naming rule here could compute it. The pattern the
        // declaration states is what the group is CREATED under and what every CodeArtifact
        // call on the group takes, while the identifier in force is the ARN that service
        // answered with — the position [`CODEBUILD_FLEET`] is in. (The DOMAIN and the
        // REPOSITORY are NOT: each of their ARNs is the plain `<type>/<name>` path the naming
        // rules compute.)
        || resource_type
            == crate::state::provisioner::codeartifact_package_groups::CODEARTIFACT_PACKAGE_GROUP
        // An Amazon Cognito identity pool is one more: `CreateIdentityPool` takes only the
        // pool's NAME — "a string that you provide" — and answers the `IdentityPoolId` it
        // minted (modelled `@pattern ^[\w-]+:[0-9a-f-]+$`, the `REGION:GUID` form), and "Ref
        // returns the Amazon Cognito identity pool ID", which is the handle every
        // cognito-identity operation takes (`GetId`, `DescribeIdentityPool`,
        // `SetIdentityPoolRoles`). No naming rule could compute that GUID, so the identifier
        // in force is the one that service answered. The pool's own NAME is its `Name`
        // attribute, which the create reports.
        || resource_type == COGNITO_IDENTITY_POOL
        // An Amazon Cognito USER POOL and an app client of one are two more:
        // `CreateUserPool` takes only the pool's `PoolName` and answers the `Id` it minted
        // (`UserPoolIdType`, `@pattern ^[\w-]+_[0-9a-zA-Z]+$` — the `<region>_<id>` form),
        // and `CreateUserPoolClient` takes the client's `ClientName` and answers the
        // `ClientId` it assigned (`ClientIdType`, `@pattern ^[\w+]+$`). Each type's `Ref`
        // returns that identifier, and it is the handle every cognito-idp operation on the
        // resource takes (`DescribeUserPool$UserPoolId`,
        // `DescribeUserPoolClient$ClientId`, `AdminCreateUser$UserPoolId`) — a pattern no
        // name CloudFormation decides satisfies — so the identifier in force is the one that
        // service answered, and the name is only what the create was made under
        // ([`crate::state::provisioning::cognito_user_pool`]).
        || resource_type == COGNITO_USER_POOL
        || resource_type == COGNITO_USER_POOL_CLIENT
        // The two Amazon Cognito MANAGED LOGIN types are two more: `CreateManagedLoginBranding`
        // takes the app client the style is for and no identifier, and answers the
        // `ManagedLoginBrandingId` it assigned; `CreateTerms` takes the documents' own name and
        // answers the `TermsId` it assigned. Each is a `uuid` no naming rule could compute, and
        // each is the handle every later call on the resource takes beside its pool, so the
        // identity in force is the one built from that answer
        // ([`crate::state::provisioner::cognito_user_pool_bindings`]).
        || resource_type
            == crate::state::provisioner::cognito_user_pool_bindings::COGNITO_MANAGED_LOGIN_BRANDING
        || resource_type == crate::state::provisioner::cognito_user_pool_bindings::COGNITO_TERMS
        // The four AWS AppConfig types are four more, for the reason their own constants
        // record ([`APPCONFIG_APPLICATION`] and its siblings): every one of those creates
        // takes the resource's NAME and no identifier, and answers the `Id` AppConfig minted
        // (`^[a-z0-9]{4,7}$`, which no name CloudFormation decides satisfies), and that id is
        // what every later call on the resource takes.
        || resource_type == APPCONFIG_APPLICATION
        || resource_type == APPCONFIG_ENVIRONMENT
        || resource_type == APPCONFIG_CONFIGURATION_PROFILE
        || resource_type == APPCONFIG_DEPLOYMENT_STRATEGY
        // The experiment DEFINITION declared over that estate is one more, and for exactly the
        // same reason ([`APPCONFIG_EXPERIMENT_DEFINITION`]): `CreateExperimentDefinition` takes
        // the definition's name and no identifier, answers the `Id` AppConfig minted in that
        // same `^[a-z0-9]{4,7}$` shape, and that id is the `ExperimentDefinitionIdentifier`
        // every later call on the definition takes.
        || resource_type == APPCONFIG_EXPERIMENT_DEFINITION
        // The EXTENSION declared over that estate and an ASSOCIATION of it are two more, for
        // the same reason ([`APPCONFIG_EXTENSION`]): `CreateExtension` takes the extension's
        // name and no identifier and `CreateExtensionAssociation` takes no identifier at all,
        // each answers the `Id` AppConfig minted in that same `^[a-z0-9]{4,7}$` shape, and that
        // id is the `ExtensionIdentifier` / `ExtensionAssociationId` every later call on the
        // resource takes.
        || resource_type == APPCONFIG_EXTENSION
        || resource_type == APPCONFIG_EXTENSION_ASSOCIATION
        // The two AppConfig ROLLOUT types are two more, for the reason their own constants
        // record ([`APPCONFIG_HOSTED_CONFIGURATION_VERSION`] and its sibling):
        // `CreateHostedConfigurationVersion` takes the content and answers the `VersionNumber`
        // AppConfig minted, which is what a hosted version's `Ref` returns, and `StartDeployment`
        // takes no identifier and answers the `DeploymentNumber` it allocated, which is the last
        // part of the triple a deployment is addressed by ([`appconfig_rollout_identity`]) — each
        // a number no naming rule could compute.
        || resource_type == APPCONFIG_HOSTED_CONFIGURATION_VERSION
        || resource_type == APPCONFIG_DEPLOYMENT
        // An experiment RUN is one more, and for the same reason ([`APPCONFIG_EXPERIMENT_RUN`]):
        // `StartExperimentRun` takes no identifier for the run and answers the `Run` number
        // AppConfig issued, which is the last part of the triple every later call on the run is
        // addressed by — a number no naming rule could compute.
        || resource_type == APPCONFIG_EXPERIMENT_RUN
        // A Secrets Manager secret is one more: `CreateSecret` takes the secret's NAME and
        // answers the `ARN` that service built for it, whose six trailing characters it draws
        // per secret ([`SECRETSMANAGER_SECRET`]) — so no naming rule could compute it — and
        // "Ref returns the ARN of the secret", which is the handle every Secrets Manager call
        // on one takes. The ARN computed here is the stand-in a declaration is resolved
        // against until that create has answered, which the deployment then re-points.
        || resource_type == SECRETSMANAGER_SECRET
        // Its ROTATION is one more, and for the same reason: the resource is the rotation
        // configured on a secret, "Ref returns the ARN of the secret", and that ARN is the
        // one `RotateSecret` answered rather than a value computed here — so the identifier
        // in force is carried forward and a later deployment applies its declaration to the
        // rotation that exists ([`SECRETSMANAGER_ROTATION_SCHEDULE`]).
        || resource_type == SECRETSMANAGER_ROTATION_SCHEDULE
        // So is its RESOURCE POLICY, for the same reason: the resource is the policy
        // attached to a secret, the identifier it is known by is that secret's ARN as
        // `PutResourcePolicy` answered it, and no naming rule here can compute the six
        // characters that ARN ends in ([`SECRETSMANAGER_RESOURCE_POLICY`]).
        || resource_type == SECRETSMANAGER_RESOURCE_POLICY
        // So is the ATTACHMENT of a target to a secret, for the same reason: the resource is
        // the connection details of a database carried in a secret, the identifier it is known
        // by is that secret's ARN as Secrets Manager answered it, and no naming rule here can
        // compute the six characters that ARN ends in
        // ([`SECRETSMANAGER_SECRET_TARGET_ATTACHMENT`]).
        || resource_type == SECRETSMANAGER_SECRET_TARGET_ATTACHMENT
        // A NESTED STACK is one more, and the clearest case of it: "Ref returns the stack
        // ID" of the stack CloudFormation created for the resource, which carries the unique
        // id that service minted for it — the name the naming rules compute is only what the
        // create was made under, exactly as a security group's is
        // (`crate::state::provisioning`'s nested-stack provider). That stack id is also what
        // `DescribeStackResource` reports as the resource's `PhysicalResourceId`, and the
        // handle every call on the child stack takes.
        || resource_type == crate::state::STACK_RESOURCE_TYPE
        // The four Elastic Load Balancing v2 types are four more: `CreateLoadBalancer`,
        // `CreateTargetGroup`, `CreateListener` and `CreateRule` take no identifier at all,
        // each answers an ARN carrying a 16-character identifier that service MINTED, and
        // every one of those types' `Ref` returns that ARN — the `Name` a load balancer or a
        // target group declares is only what the resource is called, and a listener and a rule
        // declare no name at all. So the identity in force is the one the create answered
        // ([`crate::state::provisioning::elastic_load_balancing`]), and the ARN computed here
        // is the stand-in a declaration is resolved against until then.
        || resource_type == ELB_LOAD_BALANCER
        || resource_type == ELB_TARGET_GROUP
        || resource_type == ELB_LISTENER
        || resource_type == ELB_LISTENER_RULE
        // A TRUST STORE is a fifth: `CreateTrustStore` takes the store's NAME and no
        // identifier, and answers an ARN carrying the same 16-character identifier that
        // service mints (`truststore/<name>/<id>`), which "Ref returns" — so the identity in
        // force is the one the create answered and the ARN computed here is the stand-in a
        // declaration (an HTTPS listener's `MutualAuthentication.TrustStoreArn`) is resolved
        // against until then.
        || resource_type == ELB_TRUST_STORE
        // An Amazon ECS task-definition REVISION is one more: `RegisterTaskDefinition` takes
        // the FAMILY and no identifier, and Amazon ECS allocates the revision — "the revision
        // is a version number of a task definition in a family", incremented per registration
        // — so the `family:revision` ARN "Ref returns the Amazon Resource Name (ARN) of the
        // task definition" publishes cannot be computed from the template: a family the
        // account already holds revisions of is registered at the next number, not at the
        // first. That ARN is also the `taskDefinition` handle every call on one takes
        // (`DescribeTaskDefinition`, `RunTask`, an EventBridge target's
        // `EcsParameters.TaskDefinitionArn`), so the identity in force is the one that service
        // answered ([`crate::state::provisioning`]'s task-definition provider), and the ARN
        // computed here is the stand-in a declaration is resolved against until then.
        || resource_type == ECS_TASK_DEFINITION
        // An AWS Batch job-definition REVISION is in exactly that position:
        // `RegisterJobDefinition` takes the definition's NAME and no identifier, and AWS
        // Batch allocates the revision — one past the highest revision the account holds
        // under that name — so the `<name>:<revision>` ARN "Ref returns the job definition
        // ARN" publishes cannot be computed from the template: a name the account already
        // holds revisions of is registered at the next number, not at the first. That ARN is
        // also the `jobDefinition` handle every call on one takes (`SubmitJob`,
        // `DescribeJobDefinitions`, `DeregisterJobDefinition`), so the identity in force is
        // the one that service answered
        // ([`crate::state::provisioner`]'s job-definition arms), and the ARN computed here is
        // the stand-in a declaration is resolved against until then.
        || resource_type == BATCH_JOB_DEFINITION
        // Every one of the Amazon Lex V2 types is one too: that service mints a bot's
        // `botId` and an alias's `botAliasId`, and it assigns the NUMBER a version is cut
        // under, so none of those identities is a value a template could state and the
        // identifiers the naming rules compute for one are stand-ins until the create has
        // answered ([`crate::state::provisioner::lex_bots`]). A RESOURCE POLICY is in that
        // position through the resource it is attached to: its identity is built around that
        // resource's ARN, which carries one of those minted ids.
        || lex_bots::kind_of(resource_type).is_some()
        // An Amazon S3 Tables TABLE is one more: `CreateTable` takes the table's NAME and no
        // identifier, and answers the ARN that service minted for it — whose `table/<id>`
        // segment carries an id of S3 Tables' own that a renamed table keeps, so the ARN "Ref
        // returns" is no function of the name the declaration states. That ARN is also the
        // `tableArn` handle its reads, its policy calls and its catalog take, so the identity
        // in force is the one the create answered ([`super::provisioner::s3_table_buckets`])
        // and the ARN computed here is the stand-in a declaration is resolved against until
        // then.
        || resource_type == S3TABLES_TABLE
        // Every AWS Service Catalog resource that service MINTS an identifier for is one more:
        // `CreatePortfolio`, `CreateProduct`, `CreateConstraint` and `CreateServiceAction` each
        // take no identifier at all and answer the `port-…`, `prod-…`, `cons-…` or `act-…` id
        // Service Catalog assigned — which is what each type's `Ref` returns and the handle
        // every later call on the resource takes (`DescribePortfolio$Id`,
        // `CreateConstraint$ProductId`, `DescribeServiceAction$Id`). A portfolio's
        // `DisplayName` and a product's `Name` are only what the resource is called; no
        // operation of that service takes a name where it takes one of those ids. So the
        // identifiers the naming rules compute for one are stand-ins until the create has
        // answered ([`crate::state::provisioner::service_catalog`] and the two governance
        // modules beside it).
        || resource_type == crate::state::provisioner::service_catalog::SERVICECATALOG_PORTFOLIO
        || resource_type
            == crate::state::provisioner::service_catalog::SERVICECATALOG_CLOUDFORMATION_PRODUCT
        || resource_type
            == crate::state::provisioner::service_catalog_service_actions::SERVICECATALOG_SERVICE_ACTION
        || crate::state::provisioner::service_catalog_constraints::Kind::of(resource_type)
            .is_some()
        // Both CODE SIGNING types are in that position: a signing profile's `Ref` returns the ARN
        // AWS Signer minted for it and a code signing configuration's returns the ARN AWS Lambda
        // built around the `csc-` id it assigned, and neither create takes an identifier at all —
        // the profile is created under a name CloudFormation decides and the configuration takes
        // no name whatsoever. So the identifiers the naming rules compute for one are stand-ins
        // until the create has answered ([`crate::state::provisioning::code_signing`]), and a
        // later deployment of the same declaration carries the recorded identity forward rather
        // than replacing the resource.
        || crate::state::provisioning::code_signing::kind_of(resource_type).is_some()
}

/// Whether `resource_type` is one of the six Amazon Bedrock AgentCore types whose identity is
/// the one that control plane MINTED, which is what
/// [`identity_is_service_assigned`] names them for.
///
/// One reading of the six, so the question has one answer: the registry of provisioned types
/// keys its entries by the same names ([`crate::state::provisioner`]).
fn agentcore_identity_is_assigned(resource_type: &str) -> bool {
    matches!(
        resource_type,
        crate::state::provisioner::BEDROCK_AGENTCORE_RUNTIME
            | crate::state::provisioner::BEDROCK_AGENTCORE_MEMORY
            | crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY
            | crate::state::provisioner::BEDROCK_AGENTCORE_GATEWAY_TARGET
            | crate::state::provisioner::BEDROCK_AGENTCORE_CODE_INTERPRETER
            | crate::state::provisioner::BEDROCK_AGENTCORE_BROWSER
            | crate::state::provisioner::BEDROCK_AGENTCORE_BROWSER_CUSTOM
    ) || crate::state::provisioner::agentcore_estate_resource_of(resource_type)
        .is_some_and(|resource_kind| resource_kind.identity_is_minted())
}

/// The names of the values one of the REST of that estate publishes as return values, where
/// `resource_type` is one of them ([`crate::state::provisioner::bedrock_agentcore_estate`]);
/// `None` for a type that is not.
///
/// The names live beside the arms that read each value off the control plane's own answer, so
/// this catalogue and those arms cannot name the same member differently.
fn agentcore_estate_attribute_names(resource_type: &str) -> Option<&'static [&'static str]> {
    let resource_kind = crate::state::provisioner::agentcore_estate_resource_of(resource_type)?;
    let names = resource_kind.attribute_names();
    (!names.is_empty()).then_some(names)
}

/// Whether the physical identifier of a resource of `resource_type` is an ADDRESS of the
/// endpoint this emulator is served at, so the value in force is the one the owning service
/// REPORTED and the value the naming rules compute is only another spelling of it.
///
/// One type is in that position: an `AWS::SQS::Queue`, whose "Ref returns the queue URL". A
/// queue url is the only handle every queue-addressed call takes and a client sends the string
/// it was handed straight back, so Amazon SQS reports a queue at the endpoint the call REACHED
/// rather than at that service's published regional host — and which endpoint that is depends
/// on where this emulator is served, which no template states.
///
/// What the two spellings share is the `/<accountId>/<QueueName>` PATH that names the queue, so
/// such an identifier is compared by that path
/// ([`crate::state::provisioning::is_same_resource`]) and a record matched under the other
/// spelling keeps the identifier its owning service answered with ([`crate::state::stack`]'s
/// identity pass). Without that, a re-deploy of the very same template reads as asking for a
/// DIFFERENT queue: the stack creates a second one and takes the queue every reference resolves
/// to down with it.
pub fn identity_is_a_reported_address(resource_type: &str) -> bool {
    resource_type == SQS_QUEUE
}

/// The separator CloudFormation joins the parts of a COMPOSITE physical resource id with.
///
/// Public so a reader of such an identity — a test asserting the triple a resource is known by —
/// reads the separator this service really joins with rather than a second literal of its own.
pub const COMPOSITE_IDENTITY_SEPARATOR: &str = "|";

/// The properties whose values ARE a resource's physical resource id, in the order they are
/// joined in, for a type whose primary identifier is COMPOSITE; the empty list for every
/// type a single value identifies.
///
/// Such a type declares no resource of its own: it is a binding BETWEEN resources, and what
/// identifies a binding is what it binds — so the physical resource id of one, which is
/// what `Ref` returns, is those property values joined with
/// [`COMPOSITE_IDENTITY_SEPARATOR`]:
///
/// * `AWS::WAFv2::WebACLAssociation` is `<ResourceArn>|<WebACLArn>`, the pair
///   `AssociateWebACL` takes and `DisassociateWebACL` removes;
/// * `AWS::EKS::AccessEntry` is `<ClusterName>|<PrincipalArn>`, the pair every Amazon EKS
///   operation on an access entry addresses one by;
/// * `AWS::Cognito::IdentityPoolPrincipalTag` is `<IdentityPoolId>|<IdentityProviderName>`,
///   the pair `SetPrincipalTagAttributeMap` and `GetPrincipalTagAttributeMap` address one
///   provider's attribute map by;
/// * `AWS::Cognito::IdentityPoolRoleAttachment` is the `IdentityPoolId` alone, the one value
///   `SetIdentityPoolRoles` and `GetIdentityPoolRoles` address a pool's role configuration
///   by, there being at most one per pool;
/// * `AWS::ACMPCA::Permission` is `<CertificateAuthorityArn>|<Principal>`, the pair
///   `DeletePermission` takes and `ListPermissions` reports a grant under.
///
/// A type whose resource is a sub-resource its owning API addresses by SEVERAL values is the
/// same case: an `AWS::Glue::TableOptimizer` is
/// `<CatalogId>|<DatabaseName>|<TableName>|<Type>`, the four `CreateTableOptimizer`,
/// `GetTableOptimizer` and `DeleteTableOptimizer` each take to address one optimizer, and the
/// type declares no name of its own. An `AWS::S3Tables::Namespace` is
/// `<TableBucketARN>|<Namespace>` for that reason too: `GetNamespace` and `DeleteNamespace`
/// bind both as the labels of `/namespaces/{tableBucketARN}/{namespace}`. An
/// `AWS::CodePipeline::CustomActionType` is `<Category>|<Provider>|<Version>`, the triple
/// `DeleteCustomActionType` addresses a registration by and the one `ListActionTypes` reports
/// each custom action type under, the type declaring no name of its own
/// ([`CODEPIPELINE_CUSTOM_ACTION_TYPE`]).
///
/// Because the identity IS the pair, a declaration that re-points either side of it names a
/// DIFFERENT resource: the deployment replaces the one the stack has
/// ([`super::provisioning::is_same_resource`]) and the new `Ref` names the new pair, and the
/// record the stack's own deletion acts on carries exactly the pair to unbind. Every part is
/// a create-only property of its type for that same reason
/// ([`replacement_properties`]).
///
/// A type whose primary identifier is composite for ANOTHER reason is here too: the three
/// Amplify UI Builder entities are identified by the app, the environment and the id their own
/// resource shape names ([`AMPLIFYUIBUILDER_COMPONENT`]), and the last of those is the one
/// Amplify UI Builder MINTS. So the row says what a client names one of these resources by
/// ([`crate::state::primary_identifier`]), while [`composite_identity`] answers `None` for one
/// — the declaration carries no `Id` to join — and the identity is built from the entity that
/// service answered instead ([`amplifyuibuilder_identity`]). The four WAFv2 ENTITY types are
/// the same case ([`WAFV2_ENTITY_IDENTITY`]): each is addressed by its name, the `Id` AWS WAF
/// assigned and the scope it lives in.
pub fn composite_identity_properties(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        WAFV2_WEB_ACL_ASSOCIATION => &["ResourceArn", "WebACLArn"],
        // An `AWS::WAFv2::LoggingConfiguration` is identified by the ONE web ACL it logs for.
        // The configuration is no entity of AWS WAF's own — a web ACL carries at most one per
        // log scope, which `PutLoggingConfiguration` REPLACES and `GetLoggingConfiguration`
        // reports, each addressed by the `ResourceArn` and nothing else — so that service
        // mints no identifier for one and the type declares no name of its own
        // ([`crate::state::provisioner::wafv2_logging`]).
        crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_CONFIGURATION => {
            crate::state::provisioner::wafv2_logging::WAFV2_LOGGING_CONFIGURATION_IDENTITY
        }
        EKS_ACCESS_ENTRY => &["ClusterName", "PrincipalArn"],
        // The two IAM Identity Center identity-store types: a group and a membership are each
        // identified by the identifier the store MINTED together with the store it was minted
        // in — every call of that API on one takes the `IdentityStoreId` beside the resource's
        // own id, so that id names no resource on its own. The second part is the declaration's
        // own value while the FIRST is the one the store mints, which the declaration cannot
        // carry: [`composite_identity`] therefore answers `None` for one — as it does for the
        // AmplifyUIBuilder entities above — and the identity is built from what the create
        // answered instead ([`crate::state::provisioning::identitystore_resources::identity`]).
        IDENTITYSTORE_GROUP => identitystore_resources::IDENTITYSTORE_GROUP_IDENTITY,
        IDENTITYSTORE_GROUP_MEMBERSHIP => {
            identitystore_resources::IDENTITYSTORE_GROUP_MEMBERSHIP_IDENTITY
        }
        COGNITO_IDENTITY_POOL_PRINCIPAL_TAG => &["IdentityPoolId", "IdentityProviderName"],
        // An `AWS::Cognito::IdentityPoolRoleAttachment` is identified by the ONE pool whose
        // roles it sets. The attachment is no resource of Amazon Cognito Identity's own — a
        // pool has at most one role configuration, which `SetIdentityPoolRoles` REPLACES and
        // `GetIdentityPoolRoles` reports, each addressed by the `IdentityPoolId` and nothing
        // else — so that service mints no identifier for one and the type declares no name of
        // its own. What identifies the attachment is therefore the pool it is on, which is
        // what its `Ref` returns (a `REGION:GUID` pool id, the handle every call of that
        // service takes), and re-pointing it at another pool asks for a DIFFERENT attachment:
        // the pool this one is on would keep the roles it put there.
        COGNITO_IDENTITY_POOL_ROLE_ATTACHMENT => &["IdentityPoolId"],
        // An `AWS::Glue::DataCatalogEncryptionSettings` is identified by the ONE Data Catalog
        // whose encryption it configures: the configuration is no entity of AWS Glue's own — a
        // catalog carries at most one, which `PutDataCatalogEncryptionSettings` REPLACES and
        // `GetDataCatalogEncryptionSettings` reports, each addressed by the `CatalogId` and
        // nothing else — so that service mints no identifier for one and the type declares no
        // name of its own
        // ([`crate::state::provisioner::glue_catalog_encryption`]).
        crate::state::provisioner::glue_catalog_encryption::GLUE_DATA_CATALOG_ENCRYPTION_SETTINGS => {
            crate::state::provisioner::glue_catalog_encryption::GLUE_DATA_CATALOG_ENCRYPTION_IDENTITY
        }
        // An `AWS::Glue::SchemaVersionMetadata` is identified by the version the pair is on
        // together with the pair itself: `PutSchemaVersionMetadata` stores and
        // `RemoveSchemaVersionMetadata` removes one by the three together, AWS Glue minting no
        // identifier for a pair, so re-pointing any of them asks for a DIFFERENT pair
        // ([`crate::state::provisioner::glue_schema_registry`]).
        crate::state::provisioner::glue_schema_registry::GLUE_SCHEMA_VERSION_METADATA => {
            crate::state::provisioner::glue_schema_registry::GLUE_SCHEMA_VERSION_METADATA_IDENTITY
        }
        // The six Amazon Cognito types a template declares ON a user pool that exists. The four
        // CONFIGURATION ones are in the position the role attachment above is in: each is a
        // record Amazon Cognito keeps about resources that already exist, which one call
        // REPLACES and one read reports, so that service mints no identifier for one and the
        // type declares no name — what identifies it is the level the record is stored at (the
        // pool alone for a pool's logging configuration, the pool and the app client for the
        // threat-protection and hosted-UI ones) or, for a MEMBERSHIP, the pool, the group and
        // the user every call on one names it by. The two MANAGED LOGIN ones are the
        // AmplifyUIBuilder case: the second part is the id Amazon Cognito MINTS, which the
        // declaration cannot carry, so [`composite_identity`] answers `None` for one and the
        // identity is built from what the create answered instead
        // ([`crate::state::provisioner::cognito_user_pool_bindings`]).
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_LOG_DELIVERY_CONFIGURATION => {
            crate::state::provisioner::cognito_user_pool_bindings::LOG_DELIVERY_CONFIGURATION_IDENTITY
        }
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_USER_POOL_RISK_CONFIGURATION_ATTACHMENT => {
            crate::state::provisioner::cognito_user_pool_bindings::RISK_CONFIGURATION_ATTACHMENT_IDENTITY
        }
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_USER_POOL_UI_CUSTOMIZATION_ATTACHMENT => {
            crate::state::provisioner::cognito_user_pool_bindings::UI_CUSTOMIZATION_ATTACHMENT_IDENTITY
        }
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_USER_POOL_USER_TO_GROUP_ATTACHMENT => {
            crate::state::provisioner::cognito_user_pool_bindings::USER_TO_GROUP_ATTACHMENT_IDENTITY
        }
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_MANAGED_LOGIN_BRANDING => {
            crate::state::provisioner::cognito_user_pool_bindings::MANAGED_LOGIN_BRANDING_IDENTITY
        }
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_TERMS => {
            crate::state::provisioner::cognito_user_pool_bindings::TERMS_IDENTITY
        }
        ACMPCA_PERMISSION => &["CertificateAuthorityArn", "Principal"],
        // The two Amazon EC2 transit gateway ROUTING BINDINGS, each identified by the route
        // table and the attachment it binds: the pair `AssociateTransitGatewayRouteTable` and
        // `EnableTransitGatewayRouteTablePropagation` make the binding with and their undoing
        // calls take it away by. Neither binding is a resource Amazon EC2 mints an identifier
        // for — every call on one, and every report of one, names the two together — and
        // neither type declares a name of its own
        // ([`crate::state::provisioning::ec2_transit_gateway_routing`]).
        crate::state::provisioning::ec2_transit_gateway_routing::EC2_TRANSIT_GATEWAY_ROUTE_TABLE_ASSOCIATION
        | crate::state::provisioning::ec2_transit_gateway_routing::EC2_TRANSIT_GATEWAY_ROUTE_TABLE_PROPAGATION => {
            crate::state::provisioning::ec2_transit_gateway_routing::BINDING_IDENTITY
        }
        // The STATIC ROUTE of a transit gateway route table, identified by the table it is in
        // and the destination it matches: the pair `CreateTransitGatewayRoute` puts the route
        // in the table with and `DeleteTransitGatewayRoute` takes it out by. Amazon EC2 mints
        // no identifier for a route — every call on one, and every report of one, names the
        // table and the destination together — and the type declares no name of its own. The
        // `AWS::EC2::Route` of a VPC route table is the same case ([`EC2_ROUTE`])
        // ([`crate::state::provisioning::ec2_transit_gateway_route`]).
        crate::state::provisioning::ec2_transit_gateway_route::EC2_TRANSIT_GATEWAY_ROUTE => {
            crate::state::provisioning::ec2_transit_gateway_route::ROUTE_IDENTITY
        }
        GLUE_TABLE_OPTIMIZER => &["CatalogId", "DatabaseName", "TableName", "Type"],
        // The three CLEAN ROOMS resources of a MEMBERSHIP: a configured table association, an
        // analysis template and a privacy budget template. Each is a sub-resource of ONE
        // membership — every call of that service on one binds the `membershipIdentifier` as a
        // URI label beside the resource's own uuid — so the uuid on its own names no resource of
        // the type, and what a client names an existing one by is the pair, in the order each
        // type's own schema declares it. The AmplifyUIBuilder case above: Clean Rooms MINTS that
        // uuid, which the declaration cannot carry, so this row says what a client names one by
        // while the identity in force is built from what the create answered
        // ([`crate::state::provisioner::cleanrooms_tables::membership_scoped_identity`]). A
        // CONFIGURED TABLE is not one of them: it is an account-level resource its own uuid
        // identifies.
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION => &[
            cleanrooms_tables::CONFIGURED_TABLE_ASSOCIATION_IDENTIFIER_ATTRIBUTE,
            cleanrooms_tables::MEMBERSHIP_IDENTIFIER_PROPERTY,
        ],
        cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE => &[
            cleanrooms_tables::ANALYSIS_TEMPLATE_IDENTIFIER_ATTRIBUTE,
            cleanrooms_tables::MEMBERSHIP_IDENTIFIER_PROPERTY,
        ],
        cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE => &[
            cleanrooms_tables::PRIVACY_BUDGET_TEMPLATE_IDENTIFIER_ATTRIBUTE,
            cleanrooms_tables::MEMBERSHIP_IDENTIFIER_PROPERTY,
        ],
        // The two INLINE policy types, each identified by the ONE resource whose policy it is:
        // an `AWS::SQS::QueueInlinePolicy` by the `Queue` it belongs to, which is that queue's
        // url, and an `AWS::SNS::TopicInlinePolicy` by the `TopicArn` of its topic. Neither is
        // a resource of the owning service — the policy IS that resource's `Policy` attribute
        // ([`crate::state::provisioner::application_services`] writes it) — so the type
        // declares no name and nothing mints an id for one: what identifies the policy is the
        // resource it is on, which is the single part its schema declares as its primary
        // identifier and what its `Ref` returns. The PLURAL policy types beside them
        // (`AWS::SQS::QueuePolicy`'s `Queues`, `AWS::SNS::TopicPolicy`'s `Topics`) may name
        // several resources, so no one of them identifies the policy and those keep the
        // generated id ([`SQS_QUEUE_POLICY`]).
        SQS_QUEUE_INLINE_POLICY => &["Queue"],
        SNS_TOPIC_INLINE_POLICY => &["TopicArn"],
        // An `AWS::LakeFormation::DataCellsFilter` is
        // `<TableCatalogId>|<DatabaseName>|<TableName>|<Name>`: a filter is a resource OF a
        // catalog table, which `CreateDataCellsFilter`, `GetDataCellsFilter` and
        // `DeleteDataCellsFilter` each address by those four together, and Lake Formation
        // mints no identifier for one.
        crate::state::provisioner::lake_formation_data_cells_filters::LAKEFORMATION_DATA_CELLS_FILTER => {
            crate::state::provisioner::lake_formation_data_cells_filters::DATA_CELLS_FILTER_ADDRESS
        }
        // An `AWS::FIS::TargetAccountConfiguration` is `<ExperimentTemplateId>|<AccountId>`: a
        // target account configuration is a resource OF an experiment template, which
        // `CreateTargetAccountConfiguration`, `GetTargetAccountConfiguration`,
        // `UpdateTargetAccountConfiguration` and `DeleteTargetAccountConfiguration` each bind
        // as the labels of
        // `/experimentTemplates/{experimentTemplateId}/targetAccountConfigurations/{accountId}`,
        // and AWS FIS mints no identifier for one.
        crate::state::provisioner::fis_target_account_configurations::FIS_TARGET_ACCOUNT_CONFIGURATION => {
            crate::state::provisioner::fis_target_account_configurations::TARGET_ACCOUNT_CONFIGURATION_IDENTITY
        }
        // An `AWS::EC2::ClientVpnAuthorizationRule` is named by the endpoint it is on, the
        // network it grants access to and the group it grants that network to: Amazon EC2
        // mints no identifier for an authorization rule, every call on one naming it by those
        // three, and the type declares no name of its own. Its id is the ENCODED triple
        // rather than the plain join, so it is built by its own arm
        // ([`crate::state::provisioner::client_vpn::client_vpn_authorization_rule_identity`]).
        crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_AUTHORIZATION_RULE => {
            crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_AUTHORIZATION_RULE_IDENTITY
        }
        // An `AWS::EC2::EnclaveCertificateIamRoleAssociation` is
        // `<CertificateArn>|<RoleArn>`: the access is no resource of Amazon EC2's own — that
        // service mints no identifier for one, every call on it naming the certificate and the
        // role it binds — and the type declares no name of its own.
        crate::state::provisioner::enclave_certificate_associations::EC2_ENCLAVE_CERTIFICATE_IAM_ROLE_ASSOCIATION => {
            crate::state::provisioner::enclave_certificate_associations::ENCLAVE_CERTIFICATE_ASSOCIATION_IDENTITY
        }
        CODEPIPELINE_CUSTOM_ACTION_TYPE => CODEPIPELINE_ACTION_TYPE_IDENTITY,
        S3TABLES_NAMESPACE => S3TABLES_NAMESPACE_IDENTITY,
        // The two Amazon S3 Tables POLICY types, each identified by the ONE resource whose
        // policy it is: a table bucket policy by the `TableBucketARN` of its bucket, a table
        // policy by the `TableARN` of its table. Neither is a resource of that service's own —
        // a policy IS the document `PutTableBucketPolicy`/`PutTablePolicy` attach, their reads
        // answer and their deletes take away — so nothing mints an id for one and the type
        // declares no name: what identifies the policy is the resource it is on, which is the
        // single part its schema declares as its primary identifier and what its `Ref` returns
        // ([`S3TABLES_TABLE_BUCKET_POLICY`]).
        S3TABLES_TABLE_BUCKET_POLICY => S3TABLES_TABLE_BUCKET_POLICY_IDENTITY,
        S3TABLES_TABLE_POLICY => S3TABLES_TABLE_POLICY_IDENTITY,
        // An `AWS::Location::TrackerConsumer` is `<TrackerName>|<ConsumerArn>`: the
        // association is no resource of Amazon Location's own — that service mints no
        // identifier for one, every call on it naming the tracker and the geofence collection
        // it binds — and the type declares no name of its own.
        LOCATION_TRACKER_CONSUMER => LOCATION_TRACKER_CONSUMER_IDENTITY,
        // An `AWS::RAM::PermissionAssociation` is `<PermissionArn>|<ResourceShareArn>`: the
        // attachment is no resource of RAM's own — that service mints no identifier for one,
        // `AssociateResourceSharePermission` and `DisassociateResourceSharePermission` each
        // naming the permission and the share it binds — and the type declares no name of its
        // own.
        crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION_ASSOCIATION => {
            crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION_ASSOCIATION_IDENTITY
        }
        // An `AWS::AppStream::StackFleetAssociation` is `<FleetName>|<StackName>`: the
        // association is no resource of Amazon AppStream 2.0's own — that service mints no
        // identifier for one, `AssociateFleet` and `DisassociateFleet` naming the fleet and the
        // stack it binds — and the type declares no name of its own.
        crate::state::provisioner::appstream_resources::APPSTREAM_STACK_FLEET_ASSOCIATION => {
            crate::state::provisioner::appstream_resources::APPSTREAM_ASSOCIATION_IDENTITY
        }
        // Five further `AWS::AppStream::*` types are in that same position. A DIRECTORY CONFIG
        // is the ONE directory its `DirectoryName` names, which every call of that service on
        // one takes and which it mints no identifier beside. An ENTITLEMENT is
        // `<StackName>|<Name>`, the pair `CreateEntitlement`, `UpdateEntitlement`,
        // `DescribeEntitlements` and `DeleteEntitlement` each address one by. A USER is
        // `<UserName>|<AuthenticationType>`, the pool identity `CreateUser` and `DeleteUser`
        // take. And the two BINDINGS are the triples their own calls take:
        // `<StackName>|<EntitlementName>|<ApplicationIdentifier>` for an application entitled
        // to an entitlement, and `<StackName>|<UserName>|<AuthenticationType>` for a user
        // entitled to a stack.
        crate::state::provisioner::appstream_estate::APPSTREAM_DIRECTORY_CONFIG => {
            crate::state::provisioner::appstream_estate::APPSTREAM_DIRECTORY_CONFIG_IDENTITY
        }
        crate::state::provisioner::appstream_estate::APPSTREAM_ENTITLEMENT => {
            crate::state::provisioner::appstream_estate::APPSTREAM_ENTITLEMENT_IDENTITY
        }
        crate::state::provisioner::appstream_estate::APPSTREAM_USER => {
            crate::state::provisioner::appstream_estate::APPSTREAM_USER_IDENTITY
        }
        crate::state::provisioner::appstream_estate::APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION => {
            crate::state::provisioner::appstream_estate::APPSTREAM_APPLICATION_ENTITLEMENT_ASSOCIATION_IDENTITY
        }
        crate::state::provisioner::appstream_estate::APPSTREAM_STACK_USER_ASSOCIATION => {
            crate::state::provisioner::appstream_estate::APPSTREAM_STACK_USER_ASSOCIATION_IDENTITY
        }
        // An `AWS::Backup::RestoreTestingSelection` is `<RestoreTestingPlanName>|<RestoreTesting
        // SelectionName>`: a selection is a resource OF a restore testing plan, which
        // `CreateRestoreTestingSelection`, `GetRestoreTestingSelection`,
        // `UpdateRestoreTestingSelection` and `DeleteRestoreTestingSelection` each address by
        // those two together, and AWS Backup mints no identifier for one.
        backup_resources::BACKUP_RESTORE_TESTING_SELECTION => {
            backup_resources::BACKUP_RESTORE_TESTING_SELECTION_IDENTITY
        }        // An `AWS::EMR::StudioSessionMapping` is `<StudioId>|<IdentityType>|<IdentityName>`,
        // the triple `CreateStudioSessionMapping`, `GetStudioSessionMapping` and
        // `DeleteStudioSessionMapping` each address one mapping by — Amazon EMR mints no
        // identifier for one, and the type declares no name of its own.
        crate::state::provisioner::emr_resources::EMR_STUDIO_SESSION_MAPPING => {
            crate::state::provisioner::emr_resources::EMR_STUDIO_SESSION_MAPPING_IDENTITY
        }
        AMPLIFYUIBUILDER_COMPONENT | AMPLIFYUIBUILDER_FORM | AMPLIFYUIBUILDER_THEME => {
            AMPLIFYUIBUILDER_ATTRIBUTES
        }
        // The two AWS AppConfig ROLLOUT types are in that same position: a hosted configuration
        // version is named by the application, the configuration profile and the
        // `VersionNumber` AppConfig minted, and a deployment by the application, the environment
        // and the `DeploymentNumber` it allocated — the three labels each of those APIs addresses
        // one resource by. The last part of each is that service's to mint, so
        // [`composite_identity`] answers `None` for one (the declaration carries no number to
        // join) and what the resource is PUBLISHED under is built from what the create answered
        // instead — the triple for a deployment ([`appconfig_rollout_identity`]) and the version
        // number alone for a hosted version, which is what that type's `Ref` returns.
        APPCONFIG_HOSTED_CONFIGURATION_VERSION => &[
            "ApplicationId",
            "ConfigurationProfileId",
            APPCONFIG_VERSION_NUMBER_ATTRIBUTE,
        ],
        APPCONFIG_DEPLOYMENT => &["ApplicationId", "EnvironmentId", "DeploymentNumber"],
        // An experiment RUN is in that same position: a run is addressed by the application, the
        // experiment definition and the `Run` number AppConfig issued — the three labels every
        // call of that service on one run takes, under the names the type spells the two it
        // declares with. The last part is that service's to issue, so [`composite_identity`]
        // answers `None` for one (the declaration carries no number to join) and the identity is
        // built from what the start answered instead ([`appconfig_rollout_identity`]).
        APPCONFIG_EXPERIMENT_RUN => &[
            "ApplicationIdentifier",
            "ExperimentDefinitionIdentifier",
            "Run",
        ],
        // An Application Signals INSTRUMENTATION CONFIG is in that same position: a
        // configuration is addressed by the instrumentation type, the service, the environment,
        // the signal type and the `LocationHash` that service computed — the five values
        // `GetInstrumentationConfiguration` and `DeleteInstrumentationConfiguration` each take
        // to name one — and the type declares no name of its own. The last part is that
        // service's to compute, so [`composite_identity`] answers `None` for one (the
        // declaration carries no hash to join) and the identity is built from what the create
        // answered instead ([`instrumentation_config_identity`]).
        APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG => {
            APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG_IDENTITY
        }
        // The account's own AUTOSHIFT OBSERVER NOTIFICATION STATUS is in that same position
        // for the opposite reason: `UpdateAutoshiftObserverNotificationStatus` takes the
        // status and no identifier at all, so the setting is the singleton of the account and
        // Region the call was signed for and those two are what name one. Both are read-only
        // properties of the type, so [`composite_identity`] answers `None` for one (the
        // declaration carries neither to join) and the identity is computed from the account
        // this emulator mints and the Region the stack belongs to instead
        // ([`crate::state::provisioner::arc_zonal_shift`]).
        crate::state::provisioner::arc_zonal_shift::ARC_ZONAL_SHIFT_AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS => {
            crate::state::provisioner::arc_zonal_shift::AUTOSHIFT_OBSERVER_NOTIFICATION_STATUS_ATTRIBUTES
        }
        // The three Amazon ECS types whose resource is not a named entity of its own but a
        // BINDING, each identified by the values that service's own API addresses one by: the
        // capacity-provider configuration of a cluster by that cluster (there is one per
        // cluster, and `PutClusterCapacityProviders` takes nothing else to address it), the
        // primary task set of a service by the cluster and the service whose primary task set
        // it is, and a TASK SET by the cluster, the service and the `id` Amazon ECS minted —
        // the last of which that service mints, so [`composite_identity`] answers `None` for
        // one (the declaration carries no `Id` to join) and the identity is built from what
        // the create answered instead
        // ([`crate::state::provisioner::ecs_task_sets::ecs_task_set_identity`]).
        crate::state::provisioner::ecs_cluster_capacity_providers::ECS_CLUSTER_CAPACITY_PROVIDER_ASSOCIATIONS => {
            crate::state::provisioner::ecs_cluster_capacity_providers::ECS_CLUSTER_CAPACITY_PROVIDER_ASSOCIATIONS_IDENTITY
        }
        crate::state::provisioner::ecs_task_sets::ECS_PRIMARY_TASK_SET => {
            crate::state::provisioner::ecs_task_sets::ECS_PRIMARY_TASK_SET_IDENTITY
        }
        crate::state::provisioner::ecs_task_sets::ECS_TASK_SET => {
            crate::state::provisioner::ecs_task_sets::ECS_TASK_SET_IDENTITY
        }
        // The two MEMBERS of a SageMaker AI Studio domain: a user profile is
        // `<UserProfileName>|<DomainId>` and a space `<DomainId>|<SpaceName>`, the pair
        // `CreateUserProfile`/`CreateSpace`, their reads and their deletes each take to address
        // one — SageMaker mints no identifier for either, and the member's own name identifies
        // it only within the domain that holds it, so two domains may hold the same name. Each
        // type's own order is the one its `Ref` reports the pair in, which is the order its
        // schema states the two parts of its primary identifier in: the profile's own name
        // leads, the space's domain does.
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_USER_PROFILE => {
            &["UserProfileName", "DomainId"]
        }
        crate::state::provisioning::sagemaker_studio::SAGEMAKER_SPACE => {
            &["DomainId", "SpaceName"]
        }
        // The two Amazon Lex V2 resources that live INSIDE a bot, each identified by the pair
        // its own schema declares as its primary identifier: a version by the bot and the
        // number Amazon Lex assigned it, an alias by its own id and the bot it is an alias of.
        // The half that service assigns is no part of any declaration, so
        // [`composite_identity`] answers `None` for one and the identity is built from what
        // the create answered instead
        // ([`crate::state::provisioner::lex_bots::bot_version_identity`]).
        lex_bots::LEX_BOT_VERSION => &["BotId", lex_bots::LEX_BOT_VERSION_ATTRIBUTE],
        lex_bots::LEX_BOT_ALIAS => &["BotAliasId", "BotId"],
        // The two children of the AWS Resilience Hub V2 family are in that same position: a
        // service FUNCTION is addressed by the `serviceArn` its declaration states and the
        // `serviceFunctionId` that service minted, a USER JOURNEY by the system its
        // `SystemIdentifier` names and the `userJourneyId` it minted — neither child carrying
        // an ARN of its own. The minted half is no part of any declaration, so
        // [`composite_identity`] answers `None` for one and the identity is built from what the
        // create answered instead ([`crate::state::provisioner::resiliencehubv2`]).
        resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION => {
            resiliencehubv2::RESILIENCEHUBV2_SERVICE_FUNCTION_IDENTITY
        }
        resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY => {
            resiliencehubv2::RESILIENCEHUBV2_USER_JOURNEY_IDENTITY
        }
        // The three resources an Amazon DataZone domain HOLDS are in that same position: each
        // is addressed by the domain its own `DomainIdentifier` names and the identifier that
        // service minted for it, carrying no ARN of its own. The minted half is no part of any
        // declaration, so [`composite_identity`] answers `None` for one and the identity is
        // built from what the create answered instead
        // ([`crate::state::provisioner::datazone_resources`]).
        crate::state::provisioner::datazone_resources::DATAZONE_PROJECT
        | crate::state::provisioner::datazone_resources::DATAZONE_ENVIRONMENT_PROFILE
        | crate::state::provisioner::datazone_resources::DATAZONE_PROJECT_PROFILE => {
            crate::state::provisioner::datazone_resources::DATAZONE_DOMAIN_CHILD_IDENTITY
        }
        // An `AWS::Bedrock::FlowVersion` is `<FlowArn>|<Version>`, for the same reason: a flow
        // version carries no ARN of its own — `CreateFlowVersion` answers the FLOW's `arn`
        // beside the `version` it numbered — and `GetFlowVersion` and `DeleteFlowVersion` each
        // address one by the `flowIdentifier` and the `flowVersion` together. The number is that
        // service's to allocate, so [`composite_identity`] answers `None` for one (the
        // declaration carries no `Version` to join) and the identity is built from what the
        // create answered instead ([`bedrock_flow_version_identity`]).
        BEDROCK_FLOW_VERSION => &[BEDROCK_FLOW_ARN_PROPERTY, "Version"],
        // An `AWS::Bedrock::GuardrailVersion` is `<GuardrailId>|<Version>`, for the same
        // reason: a cut revision carries no ARN of its own — `CreateGuardrailVersion` answers
        // the guardrail's `guardrailId` beside the `version` it numbered — and `GetGuardrail`
        // and `DeleteGuardrail` each address one revision by the `guardrailIdentifier` and the
        // `guardrailVersion` together. The number is that service's to allocate, so
        // [`composite_identity`] answers `None` for one (the declaration carries no `Version`
        // to join) and the identity is built from what the create answered instead
        // ([`bedrock_guardrail_version_identity`]).
        BEDROCK_GUARDRAIL_VERSION => &["GuardrailId", "Version"],
        // An `AWS::Bedrock::AutomatedReasoningPolicyVersion` is `<PolicyArn>|<Version>`, for the
        // same reason: `CreateAutomatedReasoningPolicyVersion` takes the policy to cut from and
        // NUMBERS the cut, and the two together are what every read, write and delete of the
        // snapshot addresses it by (that service joining them as the `:<version>` suffix its own
        // ARN pattern admits). The number is that service's to allocate, so
        // [`composite_identity`] answers `None` for one and the identity is built from what the
        // create answered instead ([`bedrock_policy_version_identity`]).
        BEDROCK_AUTOMATED_REASONING_POLICY_VERSION => {
            &[BEDROCK_POLICY_ARN_PROPERTY, "Version"]
        }
        // An `AWS::Bedrock::FlowAlias` is `<Arn>|<FlowArn>`, for the same reason: `GetFlowAlias`,
        // `UpdateFlowAlias` and `DeleteFlowAlias` each address one by the `aliasIdentifier` and
        // the `flowIdentifier` together. The alias's ARN is that service's to mint, so
        // [`composite_identity`] answers `None` for one and the identity is built from what the
        // create answered instead ([`bedrock_flow_alias_identity`]).
        BEDROCK_FLOW_ALIAS => &["Arn", BEDROCK_FLOW_ARN_PROPERTY],
        // The four WAFv2 ENTITY types are in that position too: a web ACL, a rule group, an IP
        // set and a regex pattern set are each addressed by the triple their own schema declares
        // as the primary identifier — the name, the `Id` WAF assigned and the scope the entity
        // lives in ([`WAFV2_ENTITY_IDENTITY`]) — and the middle part is that service's to mint,
        // so [`composite_identity`] answers `None` for one (the declaration carries no `Id` to
        // join) and the identity is built from what the create answered instead
        // ([`wafv2_entity_identity`]).
        // An Amazon Athena PREPARED STATEMENT is `<StatementName>|<WorkGroup>`:
        // `CreatePreparedStatement`, `GetPreparedStatement`, `UpdatePreparedStatement` and
        // `DeletePreparedStatement` each address one statement by its own name TOGETHER with the
        // workgroup that holds it, Athena mints no identifier for one, and two workgroups may
        // each hold a statement under the same name — so neither name identifies the statement
        // on its own. The statement's own name leads, as that type's schema states the two parts
        // of its primary identifier
        // ([`crate::state::provisioning::athena_resources::ATHENA_PREPARED_STATEMENT`]).
        crate::state::provisioning::athena_resources::ATHENA_PREPARED_STATEMENT => {
            &["StatementName", "WorkGroup"]
        }
        WAFV2_WEB_ACL | WAFV2_RULE_GROUP | WAFV2_IP_SET | WAFV2_REGEX_PATTERN_SET => {
            WAFV2_ENTITY_IDENTITY
        }
        // The two AWS Elemental MediaPackage v2 POLICY types: a channel policy is
        // `<ChannelGroupName>|<ChannelName>` and an origin endpoint policy
        // `<ChannelGroupName>|<ChannelName>|<OriginEndpointName>`. Neither is a resource of
        // that service's own — a policy IS the IAM document on a channel or on an endpoint,
        // which `PutChannelPolicy`/`PutOriginEndpointPolicy` attach, their reads answer and
        // their deletes take away — so that service mints no identifier for one and the type
        // declares no name: what identifies the policy is the names its call addresses it by,
        // which is what its schema declares as its primary identifier and what its `Ref`
        // returns.
        crate::state::provisioner::mediapackagev2_resources::MEDIAPACKAGEV2_CHANNEL_POLICY => {
            crate::state::provisioner::mediapackagev2_resources::CHANNEL_ADDRESS
        }
        crate::state::provisioner::mediapackagev2_resources::MEDIAPACKAGEV2_ORIGIN_ENDPOINT_POLICY => {
            crate::state::provisioner::mediapackagev2_resources::ORIGIN_ENDPOINT_ADDRESS
        }
        // The two AWS Service Catalog BINDING types: a product's membership of a portfolio is
        // `<PortfolioId>|<ProductId>` and a self-service action's binding to a product version
        // `<ProductId>|<ProvisioningArtifactId>|<ServiceActionId>`. Neither is a resource of
        // that service's own — `AssociateProductWithPortfolio` and
        // `AssociateServiceActionWithProvisioningArtifact` each take the ids and mint nothing,
        // and each disassociate addresses the binding by the same ids — so what identifies one
        // is the resources it names, which is what its schema declares as its primary
        // identifier and what its `Ref` returns.
        crate::state::provisioner::service_catalog::SERVICECATALOG_PORTFOLIO_PRODUCT_ASSOCIATION => {
            &["PortfolioId", "ProductId"]
        }
        crate::state::provisioner::service_catalog_service_actions::SERVICECATALOG_SERVICE_ACTION_ASSOCIATION => {
            crate::state::provisioner::service_catalog_service_actions::SERVICE_ACTION_ASSOCIATION_IDENTITY
        }
        // The `AWS::NetworkManager::*` types, every one of which AWS Network Manager addresses
        // through the GLOBAL NETWORK the object lives in: every operation of that service about
        // one binds the `GlobalNetworkId` as its URI label, so no object's own id names it on
        // its own. The three BINDINGS are the plain case — a device wired to a link, a transit
        // gateway registered with the network and a customer gateway associated with a device
        // are no objects of that service's own, it mints no identifier for one, and each
        // declaration states every part of what identifies it. The four OBJECTS inside a global
        // network are the AmplifyUIBuilder case above: that service mints their `…Id`, which the
        // declaration cannot carry, so the row says what a client names one by while the
        // identity in force is built from what the create answered
        // ([`crate::state::provisioner::network_manager`]).
        crate::state::provisioner::network_manager::NETWORKMANAGER_SITE => {
            crate::state::provisioner::network_manager::SITE_IDENTITY
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_DEVICE => {
            crate::state::provisioner::network_manager::DEVICE_IDENTITY
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_LINK => {
            crate::state::provisioner::network_manager::LINK_IDENTITY
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_CONNECTION => {
            crate::state::provisioner::network_manager::CONNECTION_IDENTITY
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_LINK_ASSOCIATION => {
            crate::state::provisioner::network_manager::LINK_ASSOCIATION_IDENTITY
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_TRANSIT_GATEWAY_REGISTRATION => {
            crate::state::provisioner::network_manager::TRANSIT_GATEWAY_REGISTRATION_IDENTITY
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_CUSTOMER_GATEWAY_ASSOCIATION => {
            crate::state::provisioner::network_manager::CUSTOMER_GATEWAY_ASSOCIATION_IDENTITY
        }
        // The DevOps Agent SERVICE ASSOCIATION, identified by the agent space it is in and the
        // `associationId` that control plane minted for it — the pair `GetAssociation` and
        // `DisassociateService` each bind as the labels of
        // `/v1/agentspaces/{agentSpaceId}/associations/{associationId}`, the type declaring no
        // name of its own. The id is that service's to MINT, so the row says what a client names
        // one by while [`composite_identity`] answers `None` for a declaration that carries no
        // `AssociationId` to join, and the identity is built from what that service answered
        // instead ([`crate::state::provisioner::devops_agent_resources::association_identity`]).
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION => {
            crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION_IDENTITY
        }
        // An `AWS::ElasticLoadBalancingV2::TrustStoreRevocation` is identified by the trust store
        // the revocation file is in and the `RevocationId` Elastic Load Balancing minted for the
        // file, which `RemoveTrustStoreRevocations`, `DescribeTrustStoreRevocations` and
        // `GetTrustStoreRevocationContent` each take together to address one file, the type
        // declaring no name of its own. The id is that service's to MINT, so the row says what a
        // client names one by while [`composite_identity`] answers `None` for a declaration that
        // carries no `RevocationId` to join, and the identity is built from what that service
        // answered instead
        // ([`crate::state::provisioning::elbv2_trust_store_revocation::revocation_identity`]).
        crate::state::provisioning::elbv2_trust_store_revocation::ELB_TRUST_STORE_REVOCATION => {
            crate::state::provisioning::elbv2_trust_store_revocation::TRUST_STORE_REVOCATION_IDENTITY
        }
        _ => &[],
    }
}

/// The physical resource id a type's composite primary identifier makes of one RESOLVED
/// property document ([`composite_identity_properties`]).
///
/// `None` for a type that has no such identifier, and for a declaration that leaves one of
/// its parts out or states it as something other than a scalar: that declaration names no
/// pair at all, so the resource keeps the identity the naming rules computed and the owning
/// service's own validation of the missing member is what judges it.
pub fn composite_identity(resource_type: &str, properties: &Value) -> Option<String> {
    // The three Amazon EC2 bindings whose identifier is a composition of their parts rather
    // than the plain join of a fixed property list.
    match resource_type {
        EC2_ROUTE => return ec2_route_identity(properties),
        EC2_VPC_GATEWAY_ATTACHMENT => return ec2_gateway_attachment_identity(properties),
        crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_AUTHORIZATION_RULE => {
            return crate::state::provisioner::client_vpn::client_vpn_authorization_rule_identity(
                properties,
            );
        }
        // An `AWS::Glue::Partition` is identified by the catalog, the database, the table and
        // the partition's own VALUES — the last of which live INSIDE its `PartitionInput`
        // rather than beside it, and the first of which defaults to the account's own catalog
        // where the declaration states none, so the identity is composed rather than joined off
        // a fixed property list
        // ([`crate::state::provisioner::glue_partitions::glue_partition_identity`]).
        crate::state::provisioner::glue_partitions::GLUE_PARTITION => {
            return crate::state::provisioner::glue_partitions::glue_partition_identity(properties);
        }
        _ => {}
    }
    let parts = composite_identity_properties(resource_type);
    if parts.is_empty() {
        return None;
    }
    let properties = properties.as_object()?;
    let values: Option<Vec<String>> = parts
        .iter()
        .map(|part| properties.get(*part).and_then(scalar_text))
        .collect();
    Some(values?.join(COMPOSITE_IDENTITY_SEPARATOR))
}

/// `AWS::EC2::Route`: ONE route of one route table. "Ref returns the ID of the resource",
/// which for this type is the pair that identifies a route — Amazon EC2 mints no identifier
/// for one, every call on a route addressing it by the table it is in and the destination it
/// matches on ([`ec2_route_identity`]).
pub const EC2_ROUTE: &str = "AWS::EC2::Route";

/// `AWS::EC2::VPCGatewayAttachment`: the attachment of ONE gateway to ONE VPC. "Ref returns
/// the name of the VPC gateway attachment", which is that pair for the same reason
/// ([`ec2_gateway_attachment_identity`]).
pub const EC2_VPC_GATEWAY_ATTACHMENT: &str = "AWS::EC2::VPCGatewayAttachment";

/// The properties of `AWS::EC2::Route` its identity and its one published attribute are read
/// off: the table the route is in, and the three a route may state its ONE destination in.
pub(super) const EC2_ROUTE_IDENTITY_MEMBERS: &[&str] = &[
    "RouteTableId",
    "DestinationCidrBlock",
    "DestinationIpv6CidrBlock",
    "DestinationPrefixListId",
];

/// The properties of `AWS::EC2::VPCGatewayAttachment` its identity is read off: the VPC, and
/// the two an attachment may name its ONE gateway in.
pub(super) const EC2_ATTACHMENT_IDENTITY_MEMBERS: &[&str] =
    &["VpcId", "InternetGatewayId", "VpnGatewayId"];

/// The ONE destination an `AWS::EC2::Route` declaration matches on, which is also the type's
/// one published attribute: "CidrBlock — the CIDR block used for the destination match".
///
/// A route matches on exactly one of the three destination properties, so the one it states is
/// the destination; `None` for a declaration that states none, which identifies no route at
/// all and is what the owning service's own validation refuses.
pub fn ec2_route_destination(properties: &Value) -> Option<String> {
    EC2_ROUTE_IDENTITY_MEMBERS
        .iter()
        .skip(1)
        .find_map(|member| properties.get(*member).and_then(scalar_text))
}

/// The physical resource id of an `AWS::EC2::Route`: `<RouteTableId>|<destination>`, the pair
/// every Amazon EC2 call on a route addresses one by, joined the way CloudFormation joins the
/// parts of a composite identifier ([`COMPOSITE_IDENTITY_SEPARATOR`]).
///
/// `None` for a declaration that does not state both halves: such a declaration names no route,
/// so the resource keeps the identity the naming rules computed and that service's own refusal
/// of the create is what judges it.
pub fn ec2_route_identity(properties: &Value) -> Option<String> {
    let route_table_id = properties.get("RouteTableId").and_then(scalar_text)?;
    let destination = ec2_route_destination(properties)?;
    Some(format!(
        "{route_table_id}{COMPOSITE_IDENTITY_SEPARATOR}{destination}"
    ))
}

/// The KIND of gateway a `AWS::EC2::VPCGatewayAttachment` puts on its VPC, as the physical
/// resource id of the attachment names it: an internet gateway and a virtual private gateway
/// are attached by calls of their own, and the attachment's identifier says which of the two
/// it is.
const EC2_INTERNET_GATEWAY_ATTACHMENT: &str = "IGW";
const EC2_VPN_GATEWAY_ATTACHMENT: &str = "VGW";

/// The physical resource id of an `AWS::EC2::VPCGatewayAttachment`: the kind of gateway
/// attached and the VPC it is attached to (`IGW|vpc-…`), the pair both detaches address the
/// attachment by, joined the way every other composite identifier is.
///
/// `None` for a declaration that names no VPC, or that names neither gateway or both: one
/// attachment attaches ONE gateway, so such a declaration names no attachment and the owning
/// service's own refusal is what judges it.
pub fn ec2_gateway_attachment_identity(properties: &Value) -> Option<String> {
    let vpc_id = properties.get("VpcId").and_then(scalar_text)?;
    let internet_gateway = properties
        .get("InternetGatewayId")
        .and_then(scalar_text)
        .is_some();
    let vpn_gateway = properties
        .get("VpnGatewayId")
        .and_then(scalar_text)
        .is_some();
    let kind = match (internet_gateway, vpn_gateway) {
        (true, false) => EC2_INTERNET_GATEWAY_ATTACHMENT,
        (false, true) => EC2_VPN_GATEWAY_ATTACHMENT,
        _ => return None,
    };
    Some(format!("{kind}{COMPOSITE_IDENTITY_SEPARATOR}{vpc_id}"))
}

/// The members `names` of one declaration, each EVALUATED: the document the identity rules
/// above read, built where the declaration is still the template's own text.
///
/// A member that cannot be evaluated — a reference to a resource this scope does not carry —
/// is left out, exactly as [`resolve_properties`] leaves it out of the document the owning
/// service is asked with.
pub(super) fn resolved_members(
    properties: &Value,
    names: &[&str],
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> Value {
    let mut resolved = serde_json::Map::new();
    for name in names {
        if let Some(value) = properties
            .get(*name)
            .and_then(|declared| text(declared, scope, 0, budget))
        {
            resolved.insert((*name).to_string(), Value::String(value));
        }
    }
    Value::Object(resolved)
}

/// Give a resource the physical id its type's composite primary identifier makes it, where
/// its type has one.
///
/// A composite identity is a function of the resource's RESOLVED properties — the other
/// resources the binding names resolve to their own identifiers first — so this is applied
/// where those are filled in ([`resolve_properties`]) rather than where the naming rules run,
/// and AGAIN once a part naming a resource whose identity its owning service mints has been
/// re-pointed at the identifier that service really assigned
/// ([`crate::state::provisioning::repointing`]).
/// A type with no composite identifier is left exactly as it is.
pub(in crate::state) fn adopt_composite_identity(resource: &mut StoredResource) {
    let Some(identity) = composite_identity(&resource.resource_type, &resource.properties) else {
        return;
    };
    adopt_identity(resource, identity);
}

/// The properties that SCOPE a resource type's physical name: the parent resource its
/// owning service addresses one of these resources INSIDE, so that the name identifies one
/// resource only together with them; the empty list for a type whose name identifies a
/// resource on its own.
///
/// A physical name identifies one resource — which is why a second resource cannot be
/// created under a name a stack already holds ([`crate::state::physical_name`]) — but for a
/// CHILD resource that name is unique only within its parent: every call of the owning
/// service that addresses one takes the parent beside the name, so two declarations stating
/// the same name under DIFFERENT parents describe two resources, and AWS creates both.
///
/// Source for each row: the members the owning API's own calls take to address one resource
/// of the type.
///
/// * a log stream lives IN a log group (`CreateLogStream`, `DeleteLogStream` and
///   `PutLogEvents` each take `logGroupName` beside `logStreamName`, and
///   `DescribeLogStreams` lists the streams of one group);
/// * a metric filter and a subscription filter are each put ON a log group
///   (`PutMetricFilter`/`DeleteMetricFilter` and
///   `PutSubscriptionFilter`/`DeleteSubscriptionFilter` take `logGroupName` beside
///   `filterName`, and the two describes list the filters of one group);
/// * a stage belongs to ONE REST API (`GetStage` and `DeleteStage` take `restApiId` beside
///   `stageName`);
/// * a stage of an HTTP or WebSocket API belongs to ONE of those APIs the same way
///   (API Gateway v2's `GetStage` and `DeleteStage` take `ApiId` beside `StageName`, both
///   `@httpLabel`s of `/v2/apis/{ApiId}/stages/{StageName}`), and "Ref returns the stage
///   name" for that type too — so two apis of one stack each carrying the `$default` stage
///   every auto-deployed HTTP api is served on are two stages, and AWS creates both;
/// * a model belongs to ONE REST API (`GetModel` and `DeleteModel` take `restApiId` beside
///   `modelName`, and a method's `requestModels` names one by that name);
/// * a DOCUMENTATION SNAPSHOT belongs to ONE REST API the same way
///   (`GetDocumentationVersion` and `DeleteDocumentationVersion` take `restApiId` beside
///   `documentationVersion`, and a stage's `documentationVersion` names one by that label), and
///   "Ref returns the documentation version" — so two apis of one stack each snapshotted under
///   one label hold two snapshots, and AWS creates both;
/// * a lifecycle hook and a scheduled action each belong to ONE Auto Scaling group
///   (`PutLifecycleHook` and `DeleteLifecycleHook` take `AutoScalingGroupName` beside
///   `LifecycleHookName`, `PutScheduledUpdateGroupAction` and `DeleteScheduledAction` take it
///   beside `ScheduledActionName`, and each type's `Ref` returns the child's own name) — so
///   two groups of one stack each carrying a hook of one name are two hooks, and AWS creates
///   both.
///
/// A type whose physical id its owning service ASSIGNS needs no row: that identifier is
/// unique by construction, so two resources of the type never resolve to one name.
pub fn name_scope_properties(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        crate::state::provisioning::logs_resources::LOGS_LOG_STREAM
        | crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER
        | crate::state::provisioning::logs_resources::LOGS_SUBSCRIPTION_FILTER => {
            &["LogGroupName"]
        }
        "AWS::ApiGateway::Stage" => &["RestApiId"],
        APIGATEWAY_MODEL => &["RestApiId"],
        APIGATEWAY_DOCUMENTATION_VERSION => &["RestApiId"],
        APIGATEWAYV2_STAGE => &["ApiId"],
        crate::state::provisioner::auto_scaling_group_children::AUTOSCALING_LIFECYCLE_HOOK
        | crate::state::provisioner::auto_scaling_group_children::AUTOSCALING_SCHEDULED_ACTION => {
            &["AutoScalingGroupName"]
        }
        // An archive rule's name identifies it WITHIN one analyzer: every call of IAM Access
        // Analyzer on a rule binds the analyzer as its own URI label beside the rule's name, so
        // two analyzers each carrying a rule of one name carry two rules.
        access_analyzer::ACCESSANALYZER_ARCHIVE_RULE => {
            &[access_analyzer::ANALYZER_NAME_PROPERTY]
        }
        // A prepared statement's name identifies it WITHIN one workgroup: every Athena call on
        // one takes the workgroup beside the statement's name, and `ListPreparedStatements`
        // lists the statements of one workgroup — so two workgroups each holding a statement of
        // one name hold two statements, and Athena creates both.
        crate::state::provisioning::athena_resources::ATHENA_PREPARED_STATEMENT => {
            &["WorkGroup"]
        }
        // A CHANNEL's name identifies it within one channel GROUP, and an ORIGIN ENDPOINT's
        // within one channel: every call of AWS Elemental MediaPackage v2 on a channel binds
        // the group as a URI label beside the channel's name, and every call on an endpoint
        // binds both — and each name "must be unique for your account in the AWS Region and
        // channel group" / "in the AWS Region and channel", which is the same statement. So two
        // groups each holding a channel of one name hold two channels, and AWS creates both.
        MEDIAPACKAGEV2_CHANNEL => {
            &[crate::state::provisioner::mediapackagev2_resources::CHANNEL_GROUP_NAME_PROPERTY]
        }
        MEDIAPACKAGEV2_ORIGIN_ENDPOINT => {
            crate::state::provisioner::mediapackagev2_resources::CHANNEL_ADDRESS
        }
        // The three children of an Amazon Cognito USER POOL this emulator creates: a group's
        // `GroupName`, a resource server's `Identifier` and a user's `Username` each identify
        // the resource WITHIN one pool — every cognito-idp call on one takes the `UserPoolId`
        // beside it (`smithy_query(query="operation",operation="CreateGroup,\
        // CreateResourceServer,AdminCreateUser")`), and that pair is what the type's schema
        // declares as its primary identifier ([`crate::state::primary_identifier`]) — so two
        // pools of one stack each holding a group of one name hold two groups, and Amazon
        // Cognito creates both.
        COGNITO_USER_POOL_GROUP | COGNITO_USER_POOL_RESOURCE_SERVER | COGNITO_USER_POOL_USER => {
            &["UserPoolId"]
        }
        // A CodeDeploy DEPLOYMENT GROUP's name identifies it WITHIN one application: every
        // CodeDeploy call on a group takes the `applicationName` beside it
        // (`smithy_query(query="operation",operation="CreateDeploymentGroup,GetDeploymentGroup,\
        // UpdateDeploymentGroup")`), that pair is what an already-exists report names one by
        // ([`crate::state::primary_identifier`]), and "Ref returns the deployment group name"
        // alone — so two applications each holding a group of one name hold two groups, and
        // CodeDeploy creates both.
        CODEDEPLOY_DEPLOYMENT_GROUP => &["ApplicationName"],
        _ => &[],
    }
}

/// The values one resource's declaration states for the properties that scope its name
/// ([`name_scope_properties`]), in that order.
///
/// A property the declaration does not state, or states as something other than a scalar,
/// contributes the empty string: two declarations that both leave the parent out are in the
/// same (unnamed) scope, which is what comparing them says.
pub fn name_scope(resource_type: &str, properties: &Value) -> Vec<String> {
    name_scope_properties(resource_type)
        .iter()
        .map(|property| {
            properties
                .get(*property)
                .and_then(scalar_text)
                .unwrap_or_default()
        })
        .collect()
}

/// The three AWS Backup resource types a stack creates in that service (the AWS Backup
/// model: `cloudFormationName: Backup`).
///
/// A VAULT is keyed by the name the template states: "Ref returns the backup vault name",
/// which is the `@httpLabel` `CreateBackupVault`, `DescribeBackupVault` and
/// `DeleteBackupVault` all address one by, so its physical id is that name
/// ([`naming_rules`] holds a generated one to the name form that service publishes).
///
/// A PLAN's and a SELECTION's identifiers are AWS Backup's OWN to mint — `Ref` of a plan
/// returns the `BackupPlanId` `CreateBackupPlan` answered with, and `CreateBackupSelection`
/// answers the `SelectionId` it assigned, neither create taking an identifier — so what a
/// stack reports for one is the id that service answered with, which is what
/// `GetBackupPlan`, `ListBackupSelections` and `GetBackupSelection` resolve. That is what
/// [`identity_is_service_assigned`] names both types for.
pub const BACKUP_VAULT: &str = "AWS::Backup::BackupVault";
pub const BACKUP_PLAN: &str = "AWS::Backup::BackupPlan";
pub const BACKUP_SELECTION: &str = "AWS::Backup::BackupSelection";

/// AWS Backup's ARN namespace, which is its model's own `awsService.arnNamespace`
/// (`backup`) — the service segment of a backup vault ARN.
pub const BACKUP_ARN_NAMESPACE: &str = "backup";

/// An Amazon Managed Grafana workspace's resource type (that service's model:
/// `cloudFormationName: Grafana`). This is a type `super::provisioning` creates in that
/// service itself, and `Ref` of the type returns the workspace id — a `^g-[0-9a-f]{10}$`
/// value only Amazon Managed Grafana mints — so the id a stack's output reports for it is
/// the one that service answered with.
pub const GRAFANA_WORKSPACE: &str = "AWS::Grafana::Workspace";

/// The three AWS Glue Data Catalog and crawler resource types a stack declares beside its
/// job definitions (that service's model: `cloudFormationName: Glue`). Each is a type
/// `super::provisioning` creates in AWS Glue itself, and each one's `Ref` returns the NAME
/// the declaration states — a database's and a table's inside the input structure the
/// owning API takes it in ([`declared_name_path`]), a crawler's as its own `Name` property
/// — which is the identifier every AWS Glue operation on one of them addresses it by, so
/// none of the three has a service-assigned identity.
pub const GLUE_DATABASE: &str = "AWS::Glue::Database";
pub const GLUE_TABLE: &str = "AWS::Glue::Table";
pub const GLUE_CRAWLER: &str = "AWS::Glue::Crawler";

/// The OPTIMIZER of one of those tables (the same `cloudFormationName: Glue`). This is a
/// type `super::provisioner` creates in AWS Glue itself, and it declares no name of its own:
/// an optimizer is a resource OF a table, which `CreateTableOptimizer`,
/// `GetTableOptimizer` and `DeleteTableOptimizer` each address by the catalog, the database,
/// the table and the optimizer's own type together — so the four properties that name it ARE
/// its identity ([`composite_identity_properties`]), and the physical id of one is those
/// values joined, which is what `Ref` of the type returns.
pub const GLUE_TABLE_OPTIMIZER: &str = "AWS::Glue::TableOptimizer";

/// An Amazon GuardDuty detector's resource type (the GuardDuty model:
/// `cloudFormationName: GuardDuty`). This is a type `super::provisioning` creates in
/// GuardDuty itself, and "Ref returns the detector's id" — `CreateDetector` takes no
/// identifier and MINTS one — so the id a stack's output reports for it is the one that
/// service answered with.
pub const GUARDDUTY_DETECTOR: &str = "AWS::GuardDuty::Detector";

/// An Amazon GuardDuty trusted IP list's resource type (the same
/// `cloudFormationName: GuardDuty`). This is a type `super::provisioning` creates in
/// GuardDuty itself, and `Ref` returns the IPSet's id — `CreateIPSet` takes no identifier
/// and MINTS one, which is the `IpSetId` `GetIPSet`, `UpdateIPSet` and `DeleteIPSet`
/// address the list by — so the id a stack reports for the resource is the one that
/// service answered with. That is what [`identity_is_service_assigned`] names it for.
pub const GUARDDUTY_IP_SET: &str = "AWS::GuardDuty::IPSet";

/// The two Amazon RDS Proxy resource types a stack creates in that service (the Amazon RDS
/// model: `cloudFormationName: RDS`).
///
/// `AWS::RDS::DBProxy`'s `Ref` returns the `DBProxyName` the declaration states, which is
/// the identifier every Amazon RDS call on a proxy takes — so it has no service-assigned
/// identity. `AWS::RDS::DBProxyTargetGroup`'s does: a proxy comes up with the one target
/// group it has, and that type's `Ref` returns the `TargetGroupArn` Amazon RDS minted for
/// it, which no naming rule could compute — which is what
/// [`identity_is_service_assigned`] names it for.
pub const RDS_DB_PROXY: &str = "AWS::RDS::DBProxy";
pub const RDS_DB_PROXY_TARGET_GROUP: &str = "AWS::RDS::DBProxyTargetGroup";

/// An AWS X-Ray sampling rule's resource type (the X-Ray model:
/// `cloudFormationName: XRay`). This is a type `super::provisioning` creates in X-Ray
/// itself, and the type's identity is the `RuleARN` `CreateSamplingRule` MINTS — a
/// declaration states the rule's name, never its ARN, and that ARN is what every X-Ray
/// call on a rule can address it by — so the identifier a stack reports for the resource
/// is the one that service answered with ([`identity_is_service_assigned`] names it for
/// exactly that).
pub const XRAY_SAMPLING_RULE: &str = "AWS::XRay::SamplingRule";

/// An AWS X-Ray GROUP's resource type (the same `cloudFormationName: XRay`). This is a type
/// `super::provisioner` creates in X-Ray itself, and the type's identity is the `GroupARN`
/// `CreateGroup` MINTS: "Ref returns the group ARN", whose resource path carries a value
/// that service draws per group beside the declared name, so no rule here could compute it
/// and the identifier a stack reports for the resource is the one that service answered with
/// ([`identity_is_service_assigned`] names it for exactly that). The group's NAME is still
/// CloudFormation's — that is what the create is made under, read off the type's own
/// `GroupName` property by the naming conventions.
pub const XRAY_GROUP: &str = "AWS::XRay::Group";

/// An AWS X-Ray RESOURCE POLICY's resource type (the same `cloudFormationName: XRay`). This
/// is a type `super::provisioner` stores in X-Ray itself, and the policy is addressed by its
/// NAME alone: `PutResourcePolicy`, `DeleteResourcePolicy` and the account's own listing each
/// take the `PolicyName` and that service mints no identifier for one, so "Ref returns the
/// policy name" — the name the declaration states, or the one CloudFormation generated for a
/// declaration that states none. The type publishes no `Fn::GetAtt` attribute, so that name
/// is the whole of what a stack reports for one, and nothing about the policy is
/// service-assigned ([`identity_is_service_assigned`] therefore does not name it).
pub const XRAY_RESOURCE_POLICY: &str = "AWS::XRay::ResourcePolicy";

/// A KMS key's resource type (the KMS model: `cloudFormationName: KMS`). This is a type
/// `super::provisioning` creates in KMS itself, and "Ref returns the key ID" — `CreateKey`
/// takes no identifier and MINTS the key id — so the id a stack reports for the resource,
/// and the ARN built from it, are the ones KMS answered with and the ones
/// `kms DescribeKey` (and every service that resolves a `KmsMasterKeyId`) resolves.
pub const KMS_KEY: &str = "AWS::KMS::Key";

/// A KMS alias's resource type (the same `cloudFormationName: KMS`). This is a type
/// `super::provisioning` creates in KMS itself, and "Ref returns the alias name" — the
/// `AliasName` the declaration states, which is what `CreateAlias` creates the alias under
/// and what every operation taking a `KeyId` resolves to the key the alias points at. The
/// type publishes no `Fn::GetAtt` attribute, so the name is the whole of what a stack
/// reports for one, and no naming rule computes it: an alias KMS would refuse the name of
/// is the refusal that service answers, which is what the deployment reports.
pub const KMS_ALIAS: &str = "AWS::KMS::Alias";

/// KMS's ARN namespace, which is its model's own `awsService.arnNamespace` (`kms`) — the
/// service segment of a key ARN.
pub const KMS_ARN_NAMESPACE: &str = "kms";

/// The three Route 53 Resolver resource types a stack creates in that service (the
/// Route 53 Resolver model: `cloudFormationName: Route53Resolver`).
///
/// Each one's identifier is Route 53 Resolver's OWN to mint — `Ref` of an endpoint returns
/// its `rslvr-out-…`/`rslvr-in-…` id, of a rule its `rslvr-rr-…` id and of a rule
/// association its `rslvr-rrassoc-…` id, and none of the three creates takes an identifier
/// — so the id a stack's output reports for one is the id that service answered with, which
/// is what `GetResolverEndpoint`, `GetResolverRule` and `GetResolverRuleAssociation`
/// resolve.
pub const ROUTE53RESOLVER_ENDPOINT: &str = "AWS::Route53Resolver::ResolverEndpoint";
pub const ROUTE53RESOLVER_RULE: &str = "AWS::Route53Resolver::ResolverRule";
pub const ROUTE53RESOLVER_RULE_ASSOCIATION: &str =
    "AWS::Route53Resolver::ResolverRuleAssociation";

/// The three Route 53 Resolver DNS Firewall resource types a stack creates in that service
/// (the same `cloudFormationName: Route53Resolver`).
///
/// Each one's identifier is Route 53 Resolver's OWN to mint, exactly as for the three types
/// above: `Ref` of a domain list returns its `rslvr-fdl-…` id, of a rule group its
/// `rslvr-frg-…` id and of a rule group association its `rslvr-frgassoc-…` id, and none of
/// the three calls that make them takes an identifier — a `Name` such a type declares is only
/// "a name that lets you identify [it], to manage and use it". So the id a stack's output
/// reports for one is the id that service answered with, which is what
/// `GetFirewallDomainList`, `GetFirewallRuleGroup` and `GetFirewallRuleGroupAssociation`
/// resolve.
pub const ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST: &str =
    "AWS::Route53Resolver::FirewallDomainList";
pub const ROUTE53RESOLVER_FIREWALL_RULE_GROUP: &str = "AWS::Route53Resolver::FirewallRuleGroup";
pub const ROUTE53RESOLVER_FIREWALL_RULE_GROUP_ASSOCIATION: &str =
    "AWS::Route53Resolver::FirewallRuleGroupAssociation";

/// The QUERY LOGGING resource types of the same service: the configuration that says where
/// Resolver delivers a VPC's query logs, and the association that puts one VPC under it (the
/// same `cloudFormationName: Route53Resolver`).
///
/// Each one's identifier is Route 53 Resolver's OWN to mint, as every type above:
/// `CreateResolverQueryLogConfig` takes no identifier for the configuration — the declaration
/// states its `Name` and its `DestinationArn` — and answers the `Id` it minted, which
/// `GetResolverQueryLogConfig`, `AssociateResolverQueryLogConfig` and
/// `DeleteResolverQueryLogConfig` each take; `AssociateResolverQueryLogConfig` answers the
/// `Id` of the association, which `GetResolverQueryLogConfigAssociation` takes.
pub const ROUTE53RESOLVER_QUERY_LOGGING_CONFIG: &str =
    "AWS::Route53Resolver::ResolverQueryLoggingConfig";
pub const ROUTE53RESOLVER_QUERY_LOGGING_CONFIG_ASSOCIATION: &str =
    "AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation";

/// The two per-VPC BEHAVIOUR configurations of the same service: whether Resolver answers a
/// VPC's reverse DNS lookups from autodefined rules, and whether it validates DNSSEC for it.
///
/// Neither is a resource a create mints: a VPC has exactly one of each, which
/// `UpdateResolverConfig` and `UpdateResolverDnssecConfig` move and `GetResolverConfig` and
/// `GetResolverDnssecConfig` report, each addressed by the VPC's own `ResourceId`. Route 53
/// Resolver still mints the configuration's own `Id`, which is what each type's `Ref`
/// returns and what that service reports the configuration under.
pub const ROUTE53RESOLVER_CONFIG: &str = "AWS::Route53Resolver::ResolverConfig";
pub const ROUTE53RESOLVER_DNSSEC_CONFIG: &str = "AWS::Route53Resolver::ResolverDNSSECConfig";

/// The Resolver that runs on an Outpost rather than in a Region (the same
/// `cloudFormationName: Route53Resolver`).
///
/// `CreateOutpostResolver` takes no identifier for it — the declaration states the Outpost,
/// the instance type and how many instances — and answers the `Id` that service minted, which
/// `GetOutpostResolver`, `UpdateOutpostResolver` and `DeleteOutpostResolver` each take.
pub const ROUTE53RESOLVER_OUTPOST_RESOLVER: &str = "AWS::Route53Resolver::OutpostResolver";

/// The two Amazon Route 53 resource types a stack creates in that service (the Route 53
/// model: `cloudFormationName: Route53`).
///
/// A hosted zone's identifier is Route 53's OWN to mint: "Ref returns the hosted zone ID",
/// `CreateHostedZone` takes no identifier and answers the `Z…` id it assigned, and that id
/// — not the zone's DNS name, which is only what the zone is CALLED — is what every
/// operation on the zone takes (`GetHostedZone$Id`, `TestDNSAnswer$HostedZoneId` and a
/// record set's own `HostedZoneId`, each a `ResourceId` of at most 32 characters). A record
/// set's identifier is CloudFormation's: "Ref returns the record name", which is the `Name`
/// its declaration states.
pub const ROUTE53_HOSTED_ZONE: &str = "AWS::Route53::HostedZone";
pub const ROUTE53_RECORD_SET: &str = "AWS::Route53::RecordSet";

/// A GROUP of record sets, which is the same declaration several times over: "a complex type
/// that contains one `RecordSet` element for each record set that you want to create".
///
/// The group is no resource of Route 53's — that service holds record sets, not groups — so
/// its identifier is the one CloudFormation's naming rules give it, and the record sets it
/// declares are applied to the zone the GROUP names in one change batch.
pub const ROUTE53_RECORD_SET_GROUP: &str = "AWS::Route53::RecordSetGroup";

/// A health check of Amazon Route 53's, the third type a stack creates in that service.
///
/// Its identifier is Route 53's own to mint the same way a hosted zone's is: "Ref returns
/// the health check ID", `CreateHealthCheck` takes no identifier and answers the id it
/// assigned, and that id — not any name, since the type declares none — is what every
/// operation on the health check takes (`GetHealthCheck$HealthCheckId`,
/// `UpdateHealthCheck$HealthCheckId` and a record set's own `HealthCheckId`).
pub const ROUTE53_HEALTH_CHECK: &str = "AWS::Route53::HealthCheck";

/// The three further Amazon Route 53 resource types a stack creates in that service: the
/// CIDR collection an IP-based record set routes through, the reusable delegation set a
/// zone can be created on, and the traffic policy a routing configuration is held as.
///
/// Each one's identifier is Route 53's OWN to mint, as a hosted zone's and a health
/// check's are. `CreateCidrCollection` takes the collection's name and answers the UUID it
/// assigned, and every call on the collection takes that UUID
/// (`ChangeCidrCollection$Id`, `ListCidrBlocks$CollectionId`, and a record set's own
/// `CidrRoutingConfig.CollectionId`). `CreateReusableDelegationSet` takes no identifier at
/// all and answers the `N…` id it assigned, which is what `GetReusableDelegationSet` and a
/// zone's own `DelegationSetId` take. `CreateTrafficPolicy` takes the policy's name and
/// document and answers the id and the version it assigned, which is what
/// `GetTrafficPolicy` and a traffic policy instance's own `TrafficPolicyId` take.
pub const ROUTE53_CIDR_COLLECTION: &str = "AWS::Route53::CidrCollection";
pub const ROUTE53_DELEGATION_SET: &str = "AWS::Route53::DelegationSet";
pub const ROUTE53_TRAFFIC_POLICY: &str = "AWS::Route53::TrafficPolicy";

/// The first character of a reusable delegation set id, and how many follow it.
///
/// Route 53 publishes one as `N` followed by uppercase alphanumerics (`N1PA6795SAMPLE` in
/// `CreateReusableDelegationSet`'s own examples), inside the 32-character bound its
/// `ResourceId` shape fixes — the same shape a hosted zone id takes under a different first
/// character. What [`return_values`] computes is a STAND-IN of that shape, replaced by the
/// id Route 53 minted once `super::provisioning` has created the set.
pub(super) const DELEGATION_SET_ID_PREFIX: &str = "N";

/// What the digest behind that stand-in is salted with — see [`HOSTED_ZONE_ID_SALT`].
pub(super) const DELEGATION_SET_ID_SALT: &str = "route53-delegation-set";

/// The `Version` the one traffic policy an `AWS::Route53::TrafficPolicy` creates carries:
/// "for a new traffic policy, the value of `Version` is always 1" (`TrafficPolicy$Version`).
/// A further version is a `CreateTrafficPolicyVersion`, which no property of this type asks
/// for.
pub const FIRST_TRAFFIC_POLICY_VERSION: u32 = 1;

/// The `RecordType` an `AWS::Route53::TrafficPolicy`'s declared `Document` states, which is
/// the `Type` that type publishes: "the DNS type of the resource record sets that Amazon
/// Route 53 creates when you use a traffic policy to create a traffic policy instance"
/// (`TrafficPolicy$Type`), read OFF the document because the create carries no type at all.
///
/// The property is a JSON document, which a template may state as the document itself or as
/// the text of one, so both forms are read. A declaration carrying neither states no record
/// type, and the attribute is then absent rather than guessed — the resource's own create is
/// what refuses such a declaration.
fn declared_record_type(properties: &Value) -> Option<String> {
    let declared = properties.get("Document")?;
    let parsed = match declared {
        Value::String(text) => ::serde_json::from_str::<Value>(text).ok()?,
        document => document.clone(),
    };
    parsed.get("RecordType").and_then(scalar_text)
}

/// Route 53's ARN namespace, which is its model's own `awsService.arnNamespace`
/// (`route53`) — the service segment of a CIDR collection's ARN.
pub const ROUTE53_ARN_NAMESPACE: &str = "route53";

/// The ARN of the reusable delegation set `id`, which is what that type's `Ref` returns.
///
/// Route 53 is a GLOBAL service and its entities belong to no account's namespace in an ARN:
/// a delegation set's ARN carries neither a Region nor an account id
/// (`arn:aws:route53:::delegationset/<id>`), the same form a hosted zone's takes
/// (`arn:aws:route53:::hostedzone/<id>`). The resource path is the entity and the bare id
/// Route 53 minted.
pub fn delegation_set_arn(id: &str) -> String {
    route53_entity_arn("delegationset", id)
}

/// The ARN of the traffic policy `id`, which is what that type's `Ref` returns — the same
/// account-less form a delegation set's takes ([`delegation_set_arn`]).
pub fn traffic_policy_arn(id: &str) -> String {
    route53_entity_arn("trafficpolicy", id)
}

/// The ARN of one Route 53 entity, as that service's own resource ARNs are written: no
/// Region, no account, and the entity and its bare id as the resource path.
fn route53_entity_arn(entity: &str, id: &str) -> String {
    format!("arn:{PARTITION}:{ROUTE53_ARN_NAMESPACE}:::{entity}/{id}")
}

/// The entity segment of a CIDR collection's ARN, as Route 53 writes it
/// (`arn:aws:route53:::cidrcollection/<id>`).
pub(crate) const ROUTE53_CIDR_COLLECTION_ENTITY: &str = "cidrcollection";

/// The reusable delegation set id an ARN of that form names: its resource path's last
/// segment, which is the bare `ResourceId` every operation on the set takes.
///
/// A value carrying no path at all is already that id, which is what a template stating one
/// literally writes. The same reading gives a traffic policy's id out of its own ARN, since
/// both are written the same way.
pub fn route53_id_in(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// The first character of a hosted zone id, and how many follow it.
///
/// Route 53 publishes a hosted zone id as `Z` followed by uppercase alphanumerics
/// (`Z1D633PJN98FT9` in `ChangeResourceRecordSets`' own examples), inside the 32-character
/// bound its `ResourceId` shape fixes. What [`return_values`] computes is a STAND-IN of that
/// shape: this is also the type `super::provisioning` creates in Route 53 itself, which
/// answers with the id IT minted — and THAT id is what the stack reports for a zone Route 53
/// created.
pub(super) const HOSTED_ZONE_ID_PREFIX: &str = "Z";
pub(super) const HOSTED_ZONE_ID_DIGITS: usize = 14;

/// What the digest behind that stand-in is salted with: the resource TYPE, so the digits are
/// this type's own and cannot collide with another arm's for a resource of the same name
/// ([`derived_digits`] — "the `salt` keeps two identifiers OF ONE resource … from being the
/// same digits").
pub(super) const HOSTED_ZONE_ID_SALT: &str = "route53-hosted-zone";

/// An AWS Certificate Manager ACME endpoint's resource type (the ACM model:
/// `cloudFormationName: CertificateManager`). This is a type `super::provisioning`
/// creates in ACM itself, and the identifier the provider reports for it is the
/// `AcmeEndpointArn` ACM minted — an ARN `CreateAcmeEndpoint` ASSIGNS, which no naming
/// rule could compute — so the identifier a stack reports for the resource is the value
/// `acm DescribeAcmeEndpoint` resolves.
pub const ACM_ACME_ENDPOINT: &str = "AWS::CertificateManager::AcmeEndpoint";

/// An AWS Certificate Manager certificate's resource type (the same model's
/// `cloudFormationName: CertificateManager`). This is a type `super::provisioning` creates
/// in ACM itself, and the identifier the provider reports for it is the `CertificateArn`
/// ACM minted — an ARN `RequestCertificate` ASSIGNS, which no naming rule could compute —
/// so the identifier a stack reports for the resource is the value `acm DescribeCertificate`
/// resolves ("Ref returns the certificate ARN").
pub const ACM_CERTIFICATE: &str = "AWS::CertificateManager::Certificate";

/// An Amazon Web Services Private CA certificate authority's resource type (the acm-pca
/// model: `cloudFormationName: ACMPCA`). This is a type `super::provisioning` creates in
/// that service itself, and the identifier the provider reports for it is the
/// `CertificateAuthorityArn` acm-pca minted — an ARN `CreateCertificateAuthority` ASSIGNS,
/// which no naming rule could compute — so the identifier a stack reports and exports for
/// the resource is the one `acm-pca DescribeCertificateAuthority` resolves ("Ref returns
/// the Amazon Resource Name (ARN) of the private CA").
pub const ACMPCA_CERTIFICATE_AUTHORITY: &str = "AWS::ACMPCA::CertificateAuthority";

/// The certificate an `AWS::ACMPCA::Certificate` has a private CA issue (the same acm-pca
/// model). `IssueCertificate` ASSIGNS its `CertificateArn` — "Ref returns the ARN of the
/// issued certificate" — so the identifier a stack reports for the resource is the one
/// `acm-pca GetCertificate` serves, and the certificate BODY it issued is this type's other
/// published return value (`Fn::GetAtt Certificate`).
pub const ACMPCA_CERTIFICATE: &str = "AWS::ACMPCA::Certificate";

/// The activation of a private CA with a certificate issued for it (the same acm-pca
/// model): the type whose deployment imports that certificate into the CA and puts the CA
/// in the status the declaration asks for. Its identity IS the CA it activates — that is
/// the one resource the activation exists about — and its published return value is the
/// complete chain the CA then presents (`Fn::GetAtt CompleteCertificateChain`).
pub const ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION: &str =
    "AWS::ACMPCA::CertificateAuthorityActivation";

/// The GRANT a private CA makes to one service principal (the same acm-pca model): the type
/// whose deployment is `CreatePermission` and whose removal is `DeletePermission`.
///
/// It declares no entity of its own and it carries no `Fn::GetAtt` value: a grant belongs to
/// the `(CertificateAuthorityArn, Principal)` pair every call of that service on one is
/// addressed by — `DeletePermission` takes exactly those two, and `ListPermissions` reports a
/// `Permission` under them — so that pair is this type's primary identifier and its physical
/// resource id ([`composite_identity_properties`]), which is what `Ref` returns.
pub const ACMPCA_PERMISSION: &str = "AWS::ACMPCA::Permission";

/// The ARN namespace AWS Step Functions mints its resources under: that model's
/// `awsService.arnNamespace`, which is `states` rather than the `StepFunctions` its
/// resource types are spelled with.
pub const STEP_FUNCTIONS_ARN_NAMESPACE: &str = "states";

/// An AWS Step Functions activity's resource type (the Step Functions model:
/// `cloudFormationName: StepFunctions`, `arnNamespace: states`). This is a type
/// `super::provisioning` creates in Step Functions itself, and "Ref returns the ARN of the
/// activity", so the handle a stack publishes for one is the ARN `sfn DescribeActivity`
/// answers with.
pub const STEP_FUNCTIONS_ACTIVITY: &str = "AWS::StepFunctions::Activity";

/// An AWS Step Functions state machine's resource type. Also created in that service, and
/// "Ref returns the ARN of the state machine" — an ARN that is a total function of the
/// Region, the account and the machine's name, so the handle a stack publishes for one is
/// the ARN `sfn DescribeStateMachine` answers with.
pub const STEP_FUNCTIONS_STATE_MACHINE: &str = "AWS::StepFunctions::StateMachine";

/// An AWS Secrets Manager secret's resource type (the Secrets Manager model:
/// `cloudFormationName: SecretsManager`, `arnNamespace: secretsmanager`). This is a type
/// `super::provisioning` creates in Secrets Manager itself, and "Ref returns the ARN of the
/// secret" — an ARN whose six trailing characters that service draws per secret, which is
/// why [`identity_is_service_assigned`] names the type: the handle a stack publishes for one
/// is the ARN `secretsmanager describe-secret` answers with, not a value a naming rule here
/// could compute.
pub const SECRETSMANAGER_SECRET: &str = "AWS::SecretsManager::Secret";

/// The rotation an AWS Secrets Manager secret is configured with, as a resource type of its
/// own. This is a type `super::provisioning` puts in force in Secrets Manager itself, and
/// "Ref returns the ARN of the secret" — the ARN of the secret the declaration's `SecretId`
/// names, which `RotateSecret` answers and whose six trailing characters that service drew
/// per secret. That is why [`identity_is_service_assigned`] names the type: the identifier
/// the resource is known by is one no naming rule here can compute, so a re-deploy carries
/// the one in force forward and the declaration is applied to the rotation that exists
/// rather than read as a different resource.
pub const SECRETSMANAGER_ROTATION_SCHEDULE: &str = "AWS::SecretsManager::RotationSchedule";

/// The resource-based policy an AWS Secrets Manager secret carries, as a resource type of
/// its own. This is a type `super::provisioning` attaches in Secrets Manager itself, and the
/// resource is the policy of the secret the declaration's `SecretId` names — so the
/// identifier it is known by is that secret's ARN, which `PutResourcePolicy` answers and
/// whose six trailing characters that service drew per secret. That is why
/// [`identity_is_service_assigned`] names the type: the identifier in force is one no naming
/// rule here can compute, so a re-deploy carries the one in force forward and the
/// declaration is applied to the policy that exists rather than read as a different
/// resource.
pub const SECRETSMANAGER_RESOURCE_POLICY: &str = "AWS::SecretsManager::ResourcePolicy";

/// The ATTACHMENT between an AWS Secrets Manager secret and the database whose connection
/// details it carries, as a resource type of its own. This is a type `super::provisioning`
/// writes into the secret in Secrets Manager itself, and the resource is the details of the
/// target the declaration's `TargetId` names carried in the secret its `SecretId` names — so the
/// identifier it is known by is that secret's ARN, whose six trailing characters that service
/// drew per secret. That is why [`identity_is_service_assigned`] names the type: the identifier
/// in force is one no naming rule here can compute, so a re-deploy carries the one in force
/// forward and the declaration is applied to the attachment that exists rather than read as a
/// different resource.
pub const SECRETSMANAGER_SECRET_TARGET_ATTACHMENT: &str =
    "AWS::SecretsManager::SecretTargetAttachment";

/// A Systems Manager Parameter Store parameter's resource type (the SSM model:
/// `cloudFormationName: SSM`). This is a type `super::provisioning` creates in Systems
/// Manager itself, and "Ref returns the name of the parameter", so the parameter a stack
/// declares is the one `ssm GetParameter` answers with.
pub const SSM_PARAMETER: &str = "AWS::SSM::Parameter";

/// The ARN namespace AWS Systems Manager mints its resources under (that model's
/// `awsService.arnNamespace`), which a parameter's own ARN carries.
pub const SSM_ARN_NAMESPACE: &str = "ssm";

/// The resource path a parameter's ARN carries before the parameter's own name:
/// `arn:aws:ssm:<region>:<account>:parameter/<name>`, as Parameter Store itself reports it
/// (`Parameter$ARN`). A hierarchical name keeps its whole path after this prefix, without the
/// leading separator the name is written with.
pub const SSM_PARAMETER_ARN_PATH: &str = "parameter/";

/// A State Manager association's resource type. This is a type `super::provisioning` creates
/// in Systems Manager itself, and "Ref returns the association ID" — the identifier that
/// service MINTS for the association, which is why [`identity_is_service_assigned`] names the
/// type: `CreateAssociation` takes no identifier for the association (the `Name` a declaration
/// states names the DOCUMENT it applies), every call on one takes that id, and the id is the
/// 8-4-4-4-12 hexadecimal the SSM model's `AssociationId` fixes
/// (`smithy_query(query="shape", shape="AssociationId")`), which no naming rule here could
/// compute.
pub const SSM_ASSOCIATION: &str = "AWS::SSM::Association";

/// The published return value an `AWS::SSM::Association` carries its identifier under
/// ("Fn::GetAtt … AssociationId: the association ID"), which is also the member Systems
/// Manager's own `AssociationDescription` reports it as.
pub const SSM_ASSOCIATION_ID_ATTRIBUTE: &str = "AssociationId";

/// The published return value an `AWS::SSM::PatchBaseline` carries its identifier under
/// ("Fn::GetAtt … Id: the ID of the patch baseline"), which is also what its `Ref` returns —
/// the `pb-…` id `CreatePatchBaseline` MINTS, which is why [`identity_is_service_assigned`]
/// names that type: the call takes no identifier for the baseline (a declaration states the
/// name it is called and the patches it approves), every Systems Manager call on one takes
/// that id, and no naming rule here could compute it.
pub const SSM_PATCH_BASELINE_ID_ATTRIBUTE: &str = "Id";

/// A Resource Groups resource group's resource type (that model:
/// `cloudFormationName: ResourceGroups`, `arnNamespace: resource-groups`). This is a type
/// `super::provisioning` creates in Resource Groups itself, and "Ref returns the group name",
/// so the group a stack declares is the one `resource-groups GetGroup` answers with.
pub const RESOURCE_GROUPS_GROUP: &str = "AWS::ResourceGroups::Group";

/// The ARN namespace Resource Groups mints its groups under (that model's
/// `awsService.arnNamespace`): the HYPHENATED `resource-groups`, which is the only namespace
/// token the modelled group-ARN form admits (`GroupArnV2`'s pattern,
/// `^arn:aws(-[a-z]+)*:resource-groups:…:group/…$`) — and is NOT what lower-casing the type's
/// `ResourceGroups` namespace segment gives.
pub const RESOURCE_GROUPS_ARN_NAMESPACE: &str = "resource-groups";

/// An EventBridge Scheduler schedule group's resource type (that model:
/// `cloudFormationName: Scheduler`, `arnNamespace: scheduler`). This is a type
/// `super::provisioning` creates in EventBridge Scheduler itself, and "Ref returns the
/// schedule group name", so the group a stack declares is the one
/// `scheduler GetScheduleGroup` answers with.
pub const SCHEDULER_SCHEDULE_GROUP: &str = "AWS::Scheduler::ScheduleGroup";

/// An EventBridge Scheduler schedule's resource type. Also created in that service, and
/// "Ref returns the schedule name", so the schedule a stack declares is one
/// `scheduler ListSchedules` reports under its group.
pub const SCHEDULER_SCHEDULE: &str = "AWS::Scheduler::Schedule";

/// The ARN namespace EventBridge Scheduler mints its resources under (that model's
/// `awsService.arnNamespace`).
pub const SCHEDULER_ARN_NAMESPACE: &str = "scheduler";

/// The schedule group a schedule declaring none lands in: `GetSchedule$GroupName` — "the
/// name of the schedule group associated with this schedule. If you omit this, the default
/// schedule group is used" — whose name is `default`, and the group whose name a schedule's
/// ARN still carries a segment for (`schedule/<group>/<name>`).
pub const DEFAULT_SCHEDULE_GROUP: &str = "default";

/// How many characters the id Amazon GuardDuty mints for a detector carries: 32 lowercase
/// hexadecimal, the form that service's own `mint_id` produces (`DETECTOR_ID_LEN` in
/// `services/service-com-amazonaws-guardduty-guarddutyapiservice/src/state.rs`).
pub(super) const DETECTOR_ID_HEX_DIGITS: usize = 32;

/// The salt the stand-in detector id is derived under (see [`derived_digits`]), so it
/// cannot collide with another identifier derived for the same resource.
pub(super) const DETECTOR_ID_SALT: &str = "guardduty/detector-id";

/// The salt the stand-in IPSet id is derived under (see [`derived_digits`]), so the
/// identifier computed for a trusted IP list cannot collide with the one computed for a
/// detector of the same name. The WIDTH is [`DETECTOR_ID_HEX_DIGITS`]: GuardDuty mints an
/// `IpSetId` with the same `mint_id` it mints a detector id with.
pub(super) const IP_SET_ID_SALT: &str = "guardduty/ip-set-id";

/// The form of the identifier Directory Service mints for a directory, from that model's own
/// `DirectoryId` (`^d-[0-9a-f]{10}$`): the prefix, and the ten lowercase hexadecimal
/// characters after it.
pub(super) const DIRECTORY_ID_PREFIX: &str = "d-";
pub(super) const DIRECTORY_ID_HEX_DIGITS: usize = 10;

/// The salt the stand-in directory id is derived under (see [`derived_digits`]), so it cannot
/// collide with another identifier derived for the same resource.
pub(super) const DIRECTORY_ID_SALT: &str = "directoryservice/directory-id";

/// The prefix of an experiment-template id, as FIS mints one (`EXT` + a base-36 suffix;
/// FIS's own `TEMPLATE_ID_PREFIX`).
pub(super) const FIS_TEMPLATE_ID_PREFIX: &str = "EXT";

/// How many characters follow [`FIS_TEMPLATE_ID_PREFIX`] in an experiment-template id:
/// FIS's own `ID_SUFFIX_LEN`, the width of the base-36 suffix every id it mints carries.
pub(super) const FIS_TEMPLATE_ID_DIGITS: usize = 12;

/// The regional host API Gateway serves a custom domain name on
/// (`DomainNameConfiguration$ApiGatewayDomainName`): the
/// `d-{id}.execute-api.{region}.amazonaws.com` form a caller aliases their own DNS record
/// to, with the id derived here for the reason [`derived_digits`] gives and replaced by
/// the one API Gateway v2 really assigned once the domain is created there.
pub(super) fn apigatewayv2_regional_domain_name(name: &str, region: &str) -> String {
    format!(
        "d-{}.execute-api.{region}.{URL_SUFFIX}",
        api_gateway_assigned_id(APIGATEWAYV2_DOMAIN_LABEL_SALT, name)
    )
}

/// The revision a task definition registered for a family the account does not hold yet
/// carries: "the first task definition that you registered to a family is given a revision
/// of 1".
pub(super) const FIRST_TASK_DEFINITION_REVISION: u32 = 1;

/// The revision a job definition registered under a name the account holds none under yet
/// carries: AWS Batch allocates "the revision of the job definition" one past the highest it
/// already holds for the name, so a first registration is revision 1.
pub(super) const FIRST_JOB_DEFINITION_REVISION: u32 = 1;

/// How many characters the id Elastic Load Balancing assigns a load balancer, a target
/// group or a listener carries: 16 lowercase hexadecimal, the form that service's own
/// `mint_id` produces (`.../app/my-load-balancer/50dc6c495c0c9188`).
pub(super) const ELB_ID_HEX_DIGITS: usize = 16;

/// The salts those ids are derived under (see [`service_assigned_label`]) — one PER KIND,
/// because Elastic Load Balancing keeps the two name spaces apart (a load balancer and a
/// target group may carry the same name) while the ids it assigns them are distinct.
pub(super) const ELB_LOAD_BALANCER_ID_SALT: &str = "elasticloadbalancing/loadbalancer-id";
pub(super) const ELB_TARGET_GROUP_ID_SALT: &str = "elasticloadbalancing/targetgroup-id";

/// The `Scheme` value of an INTERNAL load balancer, whose DNS name carries the
/// `internal-` prefix.
pub(super) const ELB_SCHEME_INTERNAL: &str = "internal";

/// The segment a load balancer's ARN carries for its `Type`: "`app` for an Application
/// Load Balancer, `net` for a Network Load Balancer, `gwy` for a Gateway Load Balancer",
/// with `application` the modelled default for the property.
pub(super) fn load_balancer_type_code(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> &'static str {
    match properties
        .get("Type")
        .and_then(|value| text(value, scope, 0, budget))
        .as_deref()
    {
        Some("network") => "net",
        Some("gateway") => "gwy",
        _ => "app",
    }
}

/// Fill in each resource's evaluated `Properties`, against the whole set of resources the
/// template declares.
///
/// This is the request the service that owns a resource is asked to create it with
/// ([`super::provisioning`](crate::state::provisioning)), so every intrinsic function in
/// the properties is evaluated here: a property naming another resource (a stream's
/// `RoleARN` from an `Fn::GetAtt`) carries that resource's value, and one that cannot be
/// evaluated is DROPPED rather than sent as a guess — which is also what CloudFormation's
/// own `AWS::NoValue` means ("removes the corresponding resource property").
///
/// `resources` is what [`provision`] produced for `template`. A declaration whose
/// `Condition` excluded it has no record there, so each record is matched to its
/// declaration by LOGICAL ID rather than by position.
///
/// A property the type's schema marks READ-ONLY is left out of that document
/// ([`super::without_read_only`]): it is a value the owning service computes rather than a
/// member of any call, so a declaration carrying one is deployed as though it did not — and
/// what every reader of the resource then reports for it is that service's own value.
pub fn resolve_properties(
    template: &Template,
    resources: &mut [StoredResource],
    scope: &Scope<'_>,
    budget: &mut Budget,
) {
    for resource in resources.iter_mut() {
        let Some(declared) = template
            .resources
            .iter()
            .find(|declared| declared.logical_id == resource.logical_id)
        else {
            continue;
        };
        resource.properties = super::without_read_only(
            &resource.resource_type,
            resolved_value(&declared.properties, scope, 0, budget).unwrap_or(Value::Null),
        );
        // A type whose primary identifier is COMPOSITE takes its physical id from that
        // resolved document: this is the first point at which the resources the binding
        // names have resolved to the identifiers they really carry.
        adopt_composite_identity(resource);
    }
}

/// One template value with every intrinsic function it carries evaluated, preserving the
/// objects and arrays around them; `None` for a value that cannot be evaluated at all.
///
/// The one entry point for evaluating a value OUTSIDE a deployment: comparing what two
/// revisions of a template declare for one property has to compare the values each would
/// really deploy, since a property that reads `!Ref Size` is a different value under a
/// different parameter value while the template text is the same.
pub fn resolve(value: &Value, scope: &Scope<'_>, budget: &mut Budget) -> Option<Value> {
    resolved_value(value, scope, 0, budget)
}

/// What CloudFormation says about an `Fn::GetAtt` naming an attribute the resource it names
/// does not publish: "Requested attribute <attribute> does not exist in schema for <resource
/// type>". Fixed text around the attribute the template asked for and the type whose schema
/// does not declare it.
///
/// The TYPE rather than the logical id, because the attributes a resource answers are a
/// property of its type's schema — the same schema the registry publishes for it
/// ([`crate::state::resource_schema`]) — so what the author has to change is the attribute
/// name, and what says why is the type that does not have it. This is the reason the
/// CONSUMING resource's create fails, which is where CloudFormation reports it: the read is
/// resolved as that resource is deployed, so the diagnosis reaches the caller as that
/// resource's `ResourceStatusReason` rather than as a refusal of the submitted template.
pub fn unsupported_attribute_reason(resource_type: &str, attribute: &str) -> String {
    format!("Requested attribute {attribute} does not exist in schema for {resource_type}")
}

/// What CloudFormation says about an `Fn::GetAtt` naming a property the type's schema HAS but
/// does not mark READ-ONLY: "Requested attribute <attribute> must be a readonly property in
/// schema for <resource type>". Fixed text around the attribute the template asked for and the
/// type whose schema carries it as something other than a readable one.
///
/// The SAME opening and the same closing as the sentence above, and a different clause between
/// them, because it is a different fact about the same read: the schema carries the property, so
/// nothing can be said about it not being in the schema — what it is not is READABLE, the
/// property being an input a create or an update carries and no value any read of the resource
/// answers ([`write_only_properties`]). An attribute resolves out of a type's READ-ONLY
/// properties ([`read_only_properties`](super::read_only_properties)), which is the condition
/// this sentence states the read against, and the type is named for the same reason the other
/// sentence names it: the attributes a resource answers are a property of its type's schema.
pub fn write_only_attribute_reason(resource_type: &str, attribute: &str) -> String {
    format!(
        "Requested attribute {attribute} must be a readonly property in schema for {resource_type}"
    )
}

/// What CloudFormation says about an `Fn::GetAtt` naming a property the type's schema CARRIES
/// and marks neither read-only nor write-only: "Attribute '<attribute>' does not exist." Fixed
/// text around the attribute the template asked for.
///
/// A THIRD sentence for a third fact about the same read, and the one the recordings of such a
/// read carry: the schema has the property, so nothing can be said about it not being in the
/// schema, and the schema does not name it write-only either, so nothing can be said about it
/// having to be a read-only one — what does not exist is the ATTRIBUTE. The name alone, and no
/// type: the type is not what the author has to change
/// ([`write_only_properties::UNREADABLE_SCHEMA_PROPERTIES`] is the class this answers for).
pub fn unreadable_attribute_reason(attribute: &str) -> String {
    format!("Attribute '{attribute}' does not exist.")
}

/// Every resource of `template` whose declaration reads an attribute the resource it names
/// does not publish, as `(the resource named, the attribute read)` keyed by the resource whose
/// declaration reads it.
///
/// `Fn::GetAtt` "returns the value of an attribute from a resource in the template", and the
/// attributes a resource publishes are the ones its record carries — for a CUSTOM RESOURCE
/// that is the `Data` its provider answered with. So this is only asked once the records are
/// settled: a resource whose attributes are not published YET reads as publishing none, and
/// a reader of this answers for the resources whose attributes are final.
///
/// What the reader REPORTS for such a read is not this module's to say: CloudFormation words
/// it one way for an attribute a type does not publish ([`unsupported_attribute_reason`]) and
/// another for a member a custom resource's own provider left out of its answer
/// ([`crate::state::provisioning::custom_resource::vendor_response_missing_attribute`]), and
/// which it is depends on the resource NAMED — so both names travel to the caller that knows
/// the type.
///
/// Only an attribute of a resource `scope` KNOWS is judged: a `GetAtt` naming a logical id
/// the scope does not carry is a reference to nothing rather than to an attribute nothing
/// publishes, which is a different error and not this one.
pub fn unresolved_attributes(
    template: &Template,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> BTreeMap<String, (String, String)> {
    let mut unresolved = BTreeMap::new();
    for declared in &template.resources {
        if let Some(read) = missing_attribute(&declared.properties, scope, 0, budget, is_unpublished)
        {
            unresolved.insert(declared.logical_id.clone(), read);
        }
    }
    unresolved
}

/// The FIRST `Fn::GetAtt` of a template's OUTPUTS naming an attribute that can never resolve,
/// as `(logical id, attribute)`; `None` for a template whose outputs read only attributes the
/// resources they name answer.
///
/// `Fn::GetAtt` "returns the value of an attribute from a resource in the template", and which
/// attributes a resource has is a property of its TYPE's schema: a read naming an attribute
/// neither the resource ANSWERS nor its type's published set declares can never resolve,
/// whatever the resources do, so the deployment that carries it cannot be carried through and
/// CloudFormation reports it in its own words ([`unsupported_attribute_reason`]) at the stage
/// the outputs would be installed
/// ([`crate::state::StoredStack::unknown_output_attribute_failure`]).
///
/// The OUTPUTS are what this is asked of, because a read inside a RESOURCE's declaration is
/// judged where that resource is created ([`unresolved_attributes`]), against the records as
/// they then stand — which is where an attribute that had merely not landed yet gets its
/// value. An output is evaluated with no resource to fail, so the failure is the deployment's,
/// and it is reported where the outputs would be installed: the resources the template
/// declares are created first and the failed operation then rolls back, taking them down
/// again.
///
/// Judged against what a resource of the TYPE can answer at all rather than against what one
/// record carries right now ([`is_not_an_attribute_of_the_type`]) for that same reason: an
/// output reading an attribute a resource of this deployment has not published YET is reading
/// a value that is about to exist, and only a read no resource of the type could ever answer
/// is one that cannot resolve.
/// Walked over the same shape and charged to the same budget as every other pass over a
/// template's values. The output's VALUE is what is walked: an output's export NAME "must not
/// depend on any resources", which the stage that reads the template refuses outright
/// ([`crate::state::template_validation`]), so no attribute read can reach a deployment from
/// there. An output the stack does not HAVE is not judged at
/// all, and neither is the untaken branch of an `Fn::If` ([`missing_attribute`]): the
/// deployment evaluates neither, so a read inside one is no read of the deployment's.
pub fn unknown_output_attribute(
    template: &Template,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> Option<(String, String)> {
    for declared in &template.outputs {
        // Only an output the stack HAS is evaluated: one the template declares under a
        // `Condition` that evaluates false is not one of them ("output values that are
        // conditionally created"), so a read inside it is a read the deployment never makes.
        // The same gate [`evaluate_outputs`] reports an output through, read the same way —
        // a condition this module cannot evaluate leaves the output judged, exactly as it
        // leaves it reported.
        let reported = declared.condition.as_deref().is_none_or(|condition| {
            condition_holds(condition, scope, 0, budget).unwrap_or(true)
        });
        if !reported {
            continue;
        }
        if let Some(read) = missing_attribute(
            &declared.value,
            scope,
            0,
            budget,
            is_not_an_attribute_of_the_type,
        ) {
            return Some(read);
        }
    }
    None
}

/// The properties of each resource of `template` whose stated value READS an attribute that
/// is not published YET, keyed by logical id.
///
/// Such a property has a value — the one the resource it names will publish — and the
/// deployment resolves it before the resource carrying it is created
/// ([`crate::state::StoredStack::resolve_deferred_declarations`], driven by
/// [`crate::state::provisioning::deferred`]). What it does NOT have is a value yet: the
/// attributes a resource publishes are the ones its record carries, and a resource whose own
/// creation is still in flight — a custom resource, whose attributes are the `Data` its
/// provider answers with, or a resource whose owning service fills them in as it brings it up
/// — publishes none of them at the instant the template is deployed. So the resolved document
/// a deployment holds for it carries no such member at all, and anything that judges that
/// document against the type's contract has to know which members are missing from it only
/// because their value has not landed ([`crate::state::property_validation`]).
///
/// Judged by the SAME relation [`unresolved_attributes`] reads — an attribute the record of
/// the resource it is read off does not carry — over a walk of the same shape and the same
/// budget. The difference is only WHEN each is asked: this one before the deployment starts,
/// where an unpublished attribute is one still to come, and that one once the records are
/// settled, where it is one the resource does not have.
pub fn deferred_property_reads(
    template: &Template,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut deferred: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for declared in &template.resources {
        let Value::Object(members) = &declared.properties else {
            continue;
        };
        let names: BTreeSet<String> = members
            .iter()
            .filter(|(_, value)| reads_an_unpublished_attribute(value, scope, 0, budget))
            .map(|(name, _)| name.clone())
            .collect();
        if !names.is_empty() {
            deferred.insert(declared.logical_id.clone(), names);
        }
    }
    deferred
}

/// Whether `value` READS an attribute that is not published yet, in either spelling an
/// attribute is read in: an `Fn::GetAtt`, and the `${Name.Attribute}` of an `Fn::Sub` source,
/// "which is an `Fn::GetAtt` by another spelling"
/// ([`super::substitution_names`] reads the variables of one).
///
/// An `Fn::If` is read down the branch its CONDITION chooses, as every other pass over a
/// template's values reads one ([`missing_attribute`] does the same): the other branch is no
/// part of the value the declaration states, so a read inside it is no read of this
/// declaration's and nothing is withheld for it.
///
/// Walked over the same document shape every other evaluation walks, and charged to the same
/// budget, so a declaration cannot drive this deeper or longer than its own evaluation.
fn reads_an_unpublished_attribute(
    value: &Value,
    scope: &Scope<'_>,
    depth: usize,
    budget: &mut Budget,
) -> bool {
    if depth > MAX_INTRINSIC_DEPTH || budget.spend(1).is_none() {
        return false;
    }
    match value {
        Value::Object(members) => {
            // The branch the condition CHOOSES is the value the declaration states, so the
            // other branch is no read of this declaration's at all — the same reading
            // [`missing_attribute`] and [`resolved_value`] give an `Fn::If`.
            if let Some(argument) = members.get(FN_IF).filter(|_| members.len() == 1) {
                return super::chosen_branch(argument, scope, depth, budget).is_some_and(
                    |chosen| {
                        reads_an_unpublished_attribute(chosen, scope, depth + 1, budget)
                    },
                );
            }
            if let Some(argument) = members.get("Fn::GetAtt").filter(|_| members.len() == 1) {
                if let Some((logical_id, attribute)) = named_attribute(argument) {
                    if is_unpublished(scope, &logical_id, &attribute) {
                        return true;
                    }
                }
            }
            if let Some(argument) = members.get(FN_SUB).filter(|_| members.len() == 1) {
                if substituted_missing_attribute(argument, scope, is_unpublished).is_some() {
                    return true;
                }
            }
            members
                .values()
                .any(|member| reads_an_unpublished_attribute(member, scope, depth + 1, budget))
        }
        Value::Array(items) => items
            .iter()
            .any(|item| reads_an_unpublished_attribute(item, scope, depth + 1, budget)),
        _ => false,
    }
}

/// Whether the resource `logical_id` of `scope` carries no attribute `attribute` — `false`
/// for a logical id the scope does not know at all, which is a reference to nothing rather
/// than to an attribute nothing publishes.
fn is_unpublished(scope: &Scope<'_>, logical_id: &str, attribute: &str) -> bool {
    scope
        .resources
        .get(logical_id)
        .is_some_and(|resource| !publishes_attribute(&resource.attributes, attribute))
}

/// Whether the read of `attribute` off the resource `logical_id` of `scope` can never
/// resolve: the resource ANSWERS no such attribute, and its type's published set does not
/// declare one either — so no state of that resource could answer it.
///
/// This is the question [`is_unpublished`] is not: that one asks what one resource carries
/// RIGHT NOW, which is also `false` for an attribute whose value has merely not landed yet,
/// while this one asks what a resource of the TYPE can answer AT ALL
/// ([`published_attribute_names`]).
///
/// `false` wherever this emulator cannot answer it, which is what keeps every other read
/// deployable: a logical id the scope does not know, a type whose published attributes it
/// carries no catalogue of, an attribute the resource's own record ANSWERS (the uniform
/// `Arn`/`Id`/`Name` names every type answers among them, which
/// [`conventional_attributes`](super::conventional_attributes) documents as deliberately
/// wider than any one type's published set), and a DOTTED read — one element of a
/// list-valued attribute, or a nested stack's `Outputs.<key>` — whose path is not an
/// attribute name the catalogue holds.
fn is_not_an_attribute_of_the_type(
    scope: &Scope<'_>,
    logical_id: &str,
    attribute: &str,
) -> bool {
    let Some(resource) = scope.resources.get(logical_id) else {
        return false;
    };
    // A property the type's schema marks WRITE-ONLY is no attribute of the type whatever the
    // resource's own record happens to carry ([`super::write_only_properties`]): it travels to
    // the create and is answered by no read, so a read of it can never resolve — and neither can
    // a read of a member under a structure that schema marks write-only, which `Fn::GetAtt`
    // names by the dotted path to it.
    if super::is_write_only_property(&resource.resource_type, attribute) {
        return true;
    }
    if attribute.contains('.') {
        return false;
    }
    if publishes_attribute(&resource.attributes, attribute) {
        return false;
    }
    let published = published_attribute_names(&resource.resource_type);
    !published.is_empty() && !published.contains(&attribute)
}

/// The FIRST attribute read of `value` that `judge` answers for, as `(logical id, attribute)`.
///
/// Both spellings an attribute is read in, exactly as [`reads_an_unpublished_attribute`]
/// counts them: an `Fn::GetAtt`, and the `${Name.Attribute}` of an `Fn::Sub` source, "which
/// is an `Fn::GetAtt` by another spelling". A read the deferral withholds a resource FOR has
/// to be a read this can report once the records are settled, or the resource is created with
/// the member that read left out instead of failing on it.
///
/// `judge` is which reads are being looked for, so the ONE walk serves both questions asked of
/// a template's attribute reads: an attribute the named resource does not carry YET
/// ([`is_unpublished`]) and one its TYPE does not publish at all
/// ([`is_not_an_attribute_of_the_type`]).
///
/// An `Fn::If` is walked down the branch its CONDITION chooses, exactly as
/// [`resolved_value`] resolves one: the other branch is no part of the value the template
/// really states, so a read inside it is a read the deployment never makes. A condition this
/// module cannot decide chooses no branch, so neither is judged.
///
/// Walked over the same document shape every other evaluation walks, and charged to the same
/// budget, so a declaration cannot drive this deeper or longer than its own evaluation.
fn missing_attribute(
    value: &Value,
    scope: &Scope<'_>,
    depth: usize,
    budget: &mut Budget,
    judge: fn(&Scope<'_>, &str, &str) -> bool,
) -> Option<(String, String)> {
    if depth > MAX_INTRINSIC_DEPTH {
        return None;
    }
    budget.spend(1)?;
    match value {
        Value::Object(members) => {
            if let Some(argument) = members.get(FN_IF).filter(|_| members.len() == 1) {
                let chosen = super::chosen_branch(argument, scope, depth, budget)?;
                return missing_attribute(chosen, scope, depth + 1, budget, judge);
            }
            if let Some(argument) = members.get("Fn::GetAtt").filter(|_| members.len() == 1) {
                if let Some((logical_id, attribute)) = named_attribute(argument) {
                    if judge(scope, &logical_id, &attribute) {
                        return Some((logical_id, attribute));
                    }
                }
            }
            if let Some(argument) = members.get(FN_SUB).filter(|_| members.len() == 1) {
                if let Some(read) = substituted_missing_attribute(argument, scope, judge) {
                    return Some(read);
                }
            }
            members
                .values()
                .find_map(|member| missing_attribute(member, scope, depth + 1, budget, judge))
        }
        Value::Array(items) => items
            .iter()
            .find_map(|item| missing_attribute(item, scope, depth + 1, budget, judge)),
        _ => None,
    }
}

/// The FIRST `${Name.Attribute}` variable of one `Fn::Sub` argument `judge` answers for — the
/// `Fn::Sub` half of [`missing_attribute`], read off the source string the same way
/// [`reads_an_unpublished_attribute`] reads it.
fn substituted_missing_attribute(
    argument: &Value,
    scope: &Scope<'_>,
    judge: fn(&Scope<'_>, &str, &str) -> bool,
) -> Option<(String, String)> {
    let source = match argument {
        Value::String(source) => Some(source.as_str()),
        Value::Array(arguments) => arguments.first().and_then(Value::as_str),
        _ => None,
    }?;
    super::substitution_names(source).into_iter().find_map(|(name, path)| {
        let attribute = path
            .as_deref()
            .and_then(|path| path.split_once('.'))
            .map(|(_, attribute)| attribute.to_string())?;
        judge(scope, &name, &attribute).then_some((name, attribute))
    })
}

/// The resource and attribute an `Fn::GetAtt` argument NAMES, for the two forms that spell
/// both out: `["<logical id>", "<attribute>", …]` and the short form's `<logical id>.<attribute>`.
///
/// `None` where either half is itself an expression — such a `GetAtt` names whatever that
/// expression resolves to, which is not something to judge against one resource's attributes.
fn named_attribute(argument: &Value) -> Option<(String, String)> {
    match argument {
        Value::Array(parts) if parts.len() >= 2 => {
            let logical_id = parts[0].as_str()?.to_string();
            let mut path = Vec::with_capacity(parts.len() - 1);
            for part in &parts[1..] {
                path.push(part.as_str()?.to_string());
            }
            Some((logical_id, path.join(".")))
        }
        Value::String(dotted) => dotted
            .split_once('.')
            .map(|(logical_id, attribute)| (logical_id.to_string(), attribute.to_string())),
        _ => None,
    }
}

/// One template value with every intrinsic function it carries evaluated, preserving the
/// objects and arrays around them; `None` for a value that cannot be evaluated at all.
pub(super) fn resolved_value(
    value: &Value,
    scope: &Scope<'_>,
    depth: usize,
    budget: &mut Budget,
) -> Option<Value> {
    if depth > MAX_INTRINSIC_DEPTH {
        return None;
    }
    budget.spend(1)?;
    match value {
        Value::Object(members) => {
            // An intrinsic function is a single-member object whose name is the
            // function's; anything else is a property map.
            if let Some((name, argument)) = sole_intrinsic(members) {
                // `Fn::If` "returns one value if the specified condition evaluates to true
                // and another value if the specified condition evaluates to false", and
                // EITHER value may be a structure rather than a scalar — a whole property
                // map, a list of policy statements, a nested list — so the branch the
                // condition chooses ([`super::chosen_branch`]) is resolved HERE, as a value,
                // keeping the objects and arrays inside it. Resolving it as an expression
                // instead would yield no value for every branch that is not text, which
                // drops the property the condition chose.
                if name == FN_IF {
                    let chosen = super::conditions::chosen_branch(argument, scope, depth, budget)?;
                    return resolved_value(chosen, scope, depth + 1, budget);
                }
                // Through the SAME guard the output path uses: the value's size is held
                // to `MAX_RESOLVED_TEXT_BYTES` and its bytes are charged against the
                // deployment's budget, so evaluating a property cannot amplify what
                // evaluating an output cannot.
                let resolved = intrinsic(name, argument, scope, depth, budget)?;
                return match bounded(resolved, budget)? {
                    // An attribute the publishing type declares BOOLEAN carries the boolean
                    // rather than the text the record stores it as, so a property typed boolean
                    // receives one ([`typed_boolean_attribute`]).
                    Resolved::Text(text) => Some(
                        typed_boolean_attribute(name, argument, scope, &text)
                            .map_or(Value::String(text), Value::Bool),
                    ),
                    Resolved::List(items) => {
                        Some(Value::Array(items.into_iter().map(Value::String).collect()))
                    }
                };
            }
            Some(Value::Object(
                members
                    .iter()
                    .filter_map(|(key, member)| {
                        Some((
                            key.clone(),
                            resolved_value(member, scope, depth + 1, budget)?,
                        ))
                    })
                    .collect(),
            ))
        }
        Value::Array(items) => {
            if items.len() > MAX_RESOLVED_LIST_LEN {
                return None;
            }
            Some(Value::Array(
                items
                    .iter()
                    .filter_map(|item| resolved_value(item, scope, depth + 1, budget))
                    .collect(),
            ))
        }
        scalar => {
            budget.spend_text(scalar_text(scalar).map_or(1, |text| text.len()))?;
            Some(scalar.clone())
        }
    }
}

/// The BOOLEAN one resolved `Fn::GetAtt` carries, where the type publishing the attribute
/// declares that return value a boolean ([`published_boolean_attribute_names`]); `None` for
/// every other expression and every other attribute, which carry the text they resolved to.
///
/// The attribute's value is read back from the text the resource's record stores it as, in the
/// one spelling a boolean has in a property document (`true`/`false`), so what is published is
/// what the owning service reported and never a value computed here: a record carrying anything
/// else under such an attribute is not a boolean, and the expression resolves as the text it is.
fn typed_boolean_attribute(
    name: &str,
    argument: &Value,
    scope: &Scope<'_>,
    text: &str,
) -> Option<bool> {
    if name != FN_GET_ATT {
        return None;
    }
    let (logical_id, attribute) = named_attribute(argument)?;
    let resource = scope.resources.get(&logical_id)?;
    published_boolean_attribute_names(&resource.resource_type)
        .contains(&attribute.as_str())
        .then(|| text.parse::<bool>().ok())
        .flatten()
}

/// The intrinsic function a single-member object names, if it names one: `Ref`, or one of
/// the `Fn::`-prefixed functions.
pub(super) fn sole_intrinsic(members: &Map<String, Value>) -> Option<(&str, &Value)> {
    let mut entries = members.iter();
    let (name, argument) = entries.next()?;
    if entries.next().is_some() {
        return None;
    }
    (name == "Ref" || name.starts_with("Fn::")).then_some((name.as_str(), argument))
}

/// How many hexadecimal characters the service-assigned label of an Amazon RDS endpoint
/// carries: an RDS endpoint's middle label is 12 characters
/// (`mydb.cluster-c7g8h9i0j1k2.us-east-1.rds.amazonaws.com`).
pub(super) const RDS_ENDPOINT_LABEL_HEX_DIGITS: usize = 12;

/// The salt an RDS endpoint label is derived under (see [`service_assigned_label`]).
pub(super) const RDS_ENDPOINT_LABEL_SALT: &str = "rds/endpoint";

/// The salt a Secrets Manager secret ARN's suffix is derived under, so a secret's ARN
/// suffix and any endpoint label of the same name are different digits.
pub(super) const SECRET_ARN_SUFFIX_SALT: &str = "secretsmanager/secret";

/// How many characters an Amazon RDS immutable resource id carries after its prefix:
/// `DbClusterResourceId`/`DbiResourceId` are published as `cluster-`/`db-` plus 26
/// characters.
pub(super) const RDS_RESOURCE_ID_DIGITS: usize = 26;

/// The `Fn::GetAtt` attribute an `AWS::RDS::DBCluster` and an `AWS::RDS::DBInstance` each
/// publish for the secret Amazon RDS generates and manages the master user password in, from
/// those two types' own "Return values" sections. The dotted name is a member of the
/// resource's read-only `MasterUserSecret` property, exactly as `Endpoint.Address` is a
/// member of its `Endpoint`.
///
/// The VALUE is one only Amazon RDS can produce — it mints the secret in Amazon Web Services
/// Secrets Manager when a declaration turns `ManageMasterUserPassword` on — so the arm below
/// computes a stand-in for it and the provisioning arm re-points it at what that service
/// answered (`crate::state::provisioner::push_master_user_secret_attribute`).
pub(crate) const MASTER_USER_SECRET_ARN_ATTRIBUTE: &str = "MasterUserSecret.SecretArn";

/// How many characters the service-assigned suffix of a Secrets Manager secret ARN
/// carries: "Secrets Manager automatically adds a hyphen and six random characters after
/// the secret name at the end of the ARN".
pub(super) const SECRET_ARN_SUFFIX_CHARACTERS: usize = 6;

/// How many hexadecimal characters an Amazon EC2 resource id carries after its prefix: the
/// current (long) id form is 17 (`sg-0123456789abcdef0`).
pub(super) const EC2_ID_HEX_DIGITS: usize = 17;

/// The Amazon EC2 VPC-network resource types whose published `Ref` return value is an EC2
/// resource IDENTIFIER rather than a name.
///
/// Amazon EC2 takes no name on any of these creates: it ASSIGNS the resource an identifier
/// of its own published form (`vpc-`, `subnet-`, `sg-`, `igw-`, … followed by
/// [`EC2_ID_HEX_DIGITS`] hexadecimal characters). A declaration of one of these types
/// therefore names the resource nowhere, and CloudFormation's
/// `<stack name>-<logical id>-<unique id>` name is no identifier any EC2 API would take for
/// it — which is what each type's own "Return values" section says: "Ref returns the ID of
/// the VPC", "Ref returns the subnet ID", "Ref returns the ID of the security group", "Ref
/// returns the ID of the internet gateway", and so on.
///
/// [`ec2_network_identity`] is what gives a resource of one of them an identifier of that
/// form, so a property of another resource that references it (a Resolver endpoint's
/// `IpAddresses[].SubnetId`, a DB subnet group's `SubnetIds`) carries a value the owning
/// service's own API accepts instead of a name it refuses.
///
/// For the three types this emulator really CREATES in Amazon EC2 — [`EC2_VPC`],
/// [`EC2_SUBNET`] and [`EC2_SECURITY_GROUP`] ([`super::provisioner`]) — that computed value
/// is only the STAND-IN a declaration is resolved against before any of those resources
/// exists: [`identity_is_service_assigned`] names all three, so the identifier in force is
/// the one EC2 answered its create with. For the rest it is still the identifier the stack
/// reports, because nothing here holds such a resource yet.
pub const EC2_VPC: &str = "AWS::EC2::VPC";
pub const EC2_SUBNET: &str = "AWS::EC2::Subnet";
pub const EC2_SECURITY_GROUP: &str = "AWS::EC2::SecurityGroup";
pub const EC2_INTERNET_GATEWAY: &str = "AWS::EC2::InternetGateway";
pub const EC2_ROUTE_TABLE: &str = "AWS::EC2::RouteTable";
pub const EC2_NETWORK_ACL: &str = "AWS::EC2::NetworkAcl";
pub const EC2_NETWORK_INTERFACE: &str = "AWS::EC2::NetworkInterface";
pub const EC2_NAT_GATEWAY: &str = "AWS::EC2::NatGateway";
pub const EC2_VPC_ENDPOINT: &str = "AWS::EC2::VPCEndpoint";
pub const EC2_DHCP_OPTIONS: &str = "AWS::EC2::DHCPOptions";
pub const EC2_VPN_GATEWAY: &str = "AWS::EC2::VPNGateway";

/// The three Amazon VPC IPAM types, whose own names live beside the arms that provision them
/// ([`crate::state::provisioning::ec2_ipam`]), so this catalogue and that provisioner cannot
/// name the same type differently.
pub(in crate::state) use crate::state::provisioning::ec2_ipam::{
    EC2_IPAM, EC2_IPAM_POOL, EC2_IPAM_SCOPE,
};

/// The four Amazon EC2 TRANSIT GATEWAY types, and the names of the attributes each publishes,
/// which live beside the arms that provision them
/// ([`crate::state::provisioning::ec2_transit_gateway`]) for the reason the IPAM types' names
/// do: this catalogue and that provisioner cannot then name the same type or the same attribute
/// differently.
pub(in crate::state) use crate::state::provisioning::ec2_transit_gateway::{
    EC2_TRANSIT_GATEWAY, EC2_TRANSIT_GATEWAY_ATTACHMENT, EC2_TRANSIT_GATEWAY_ROUTE_TABLE,
    EC2_TRANSIT_GATEWAY_VPC_ATTACHMENT,
};

/// `AWS::EC2::SubnetRouteTableAssociation`: the association that puts one route table on one
/// subnet. Not a `<prefix>-` resource of its own in the sense the types above are — the
/// association's identity is the `rtbassoc-…` id `AssociateRouteTable` answers — which is why
/// [`identity_is_service_assigned`] names it: a declaration states the subnet and the table,
/// never that id.
pub const EC2_SUBNET_ROUTE_TABLE_ASSOCIATION: &str = "AWS::EC2::SubnetRouteTableAssociation";

/// `AWS::EC2::EIP`: an Elastic IP address of the account. Not a VPC-network type whose
/// identity is an Amazon EC2 `<prefix>-` id — "Ref returns the Elastic IP address" — but its
/// `AllocationId` return value is one, which is why it is read here.
pub const EC2_EIP: &str = "AWS::EC2::EIP";

/// `AWS::EC2::SecurityGroupIngress` and `AWS::EC2::SecurityGroupEgress`: ONE rule of a security
/// group, declared as a resource of its own rather than inline on the group
/// ([`EC2_SECURITY_GROUP`]'s `SecurityGroupIngress` / `SecurityGroupEgress` properties). The
/// resource IS the rule, and its identity is the `sgr-…` id Amazon EC2 mints for the rule the
/// authorize call adds — which is why [`identity_is_service_assigned`] names both types: a
/// declaration states the group and the permission, never that id.
pub const EC2_SECURITY_GROUP_INGRESS: &str = "AWS::EC2::SecurityGroupIngress";
pub const EC2_SECURITY_GROUP_EGRESS: &str = "AWS::EC2::SecurityGroupEgress";

/// `AWS::EC2::Volume`: an Amazon EBS volume. It is not a VPC-network type, but its identity
/// is read exactly the same way — `CreateVolume` takes no name, Amazon EC2 assigns the
/// `vol-…` identifier and "Ref returns the volume ID" — so a declaration of one carries an
/// identifier of that form rather than a generated name, and
/// [`identity_is_service_assigned`] names the type because the identifier in force is the
/// one that service answered its create with.
pub const EC2_VOLUME: &str = "AWS::EC2::Volume";

/// `AWS::EC2::LaunchTemplate`: a launch template of Amazon EC2. Its identity is read the
/// same way the VPC-network types' are: `CreateLaunchTemplate` takes the template's NAME and
/// assigns the `lt-…` identifier itself, and that type's "Return values" publishes "Ref
/// returns the launch template ID" beside the `LaunchTemplateId`, `LatestVersionNumber` and
/// `DefaultVersionNumber` attributes — so a declaration of one carries an identifier of that
/// form rather than the name, and [`identity_is_service_assigned`] names the type because
/// the identifier in force is the one EC2 answered the create with.
pub const EC2_LAUNCH_TEMPLATE: &str = "AWS::EC2::LaunchTemplate";

/// The version a launch template's FIRST version carries, which is the one
/// `CreateLaunchTemplate` creates: version numbering starts at 1 and "you can't specify,
/// change, or replace the numbering of launch template versions"
/// (`CreateLaunchTemplateVersion`). It is the stand-in both version attributes carry before
/// the create — the deployment re-points them at the numbers EC2 answered
/// ([`super::provisioning::repoint_references`]).
pub const FIRST_LAUNCH_TEMPLATE_VERSION: &str = "1";

/// `AWS::AutoScaling::AutoScalingGroup`: an Auto Scaling group of Amazon EC2 Auto Scaling.
/// "Ref returns the name of the Auto Scaling group", which is the name the declaration states
/// or the one CloudFormation generated for it — the physical id the naming rules already
/// compute — so the type carries no arm in [`return_values`] and is not in
/// [`identity_is_service_assigned`]: the group is CREATED under that name
/// ([`super::provisioner`]).
pub const AUTOSCALING_GROUP: &str = "AWS::AutoScaling::AutoScalingGroup";

/// `AWS::EC2::Instance`: an Amazon EC2 instance. Its identity is read the same way again —
/// `RunInstances` takes no name, Amazon EC2 assigns the `i-…` identifier and "Ref returns the
/// ID of the instance" — so a declaration of one carries an identifier of that form rather
/// than a generated name, and [`identity_is_service_assigned`] names the type because the
/// identifier in force is the one that service answered the launch with
/// (`crate::state::provisioning`'s instance provider).
pub const EC2_INSTANCE: &str = "AWS::EC2::Instance";

/// `AWS::EC2::SpotFleet`: a Spot Fleet request of Amazon EC2. Its identity is read the same way
/// again — `RequestSpotFleet` takes no identifier, Amazon EC2 assigns the `sfr-…` identifier and
/// "Ref returns the Spot Fleet request ID" — so a declaration of one carries an identifier of
/// that form rather than a generated name, and [`identity_is_service_assigned`] names the type
/// because the identifier in force is the one that service answered the request with
/// (`crate::state::provisioning`'s Spot Fleet provider). Its one `Fn::GetAtt` attribute ("Id:
/// the ID of the Spot Fleet") is that same identifier.
pub const EC2_SPOT_FLEET: &str = "AWS::EC2::SpotFleet";

/// The identifier Amazon EC2 assigns a declared resource of one of the VPC-network types
/// above: `<prefix>-` plus [`EC2_ID_HEX_DIGITS`] lowercase hexadecimal characters, derived
/// from the resource's name ([`generated_service_id`]) so it is stable across reads and
/// across a re-deployment of the same declaration.
///
/// `identifier_attribute` is the `Fn::GetAtt` attribute that type publishes FOR that
/// identifier (`VpcId`, `SubnetId`, `GroupId`, `Id`, …), recorded with the same value — so
/// the id a `Ref` answers and the id that attribute answers cannot disagree. A published
/// attribute that is the PROPERTY the template declared (a VPC's `CidrBlock`, a subnet's
/// `AvailabilityZone` and `VpcId`) is attached from the declaration itself
/// ([`attach_attributes`]), and one that is ANOTHER EC2 resource's identifier (a VPC's
/// `DefaultSecurityGroup` and `DefaultNetworkAcl`) is left out: nothing here holds that
/// resource, and reporting an id for one that does not exist would be worse than reporting
/// none.
pub(super) fn ec2_network_identity(
    prefix: &str,
    identifier_attribute: &str,
    name: &str,
    attributes: &mut BTreeMap<String, String>,
) -> String {
    let id = generated_service_id(prefix, name, EC2_ID_HEX_DIGITS);
    attributes.insert(identifier_attribute.to_string(), id.clone());
    id
}

/// The `AWS::ECS::Service` resource type: a service running on an ECS cluster.
///
/// `pub(crate)` because the type's own NAME is read outside this module as well as in it: the
/// provisioner that CREATES the service in Amazon ECS keys its catalogue entry by it
/// ([`crate::state::provisioner::ecs_services`]).
pub(crate) const ECS_SERVICE: &str = "AWS::ECS::Service";

/// The two AWS Lambda types whose published identifier is the FUNCTION's ARN with a
/// qualifier: a published version's carries the version number, an alias's the alias name.
/// Both are therefore resolved once the function the declaration names has an identity,
/// which is what [`identity_depends_on_another_resource`] names them for.
///
/// The ALIAS's name is visible to the rest of this service's state because the UPDATE POLICY
/// that hands its traffic shift to CodeDeploy is read only for that type
/// ([`crate::state::codedeploy_alias_update`]).
pub(super) const LAMBDA_VERSION: &str = "AWS::Lambda::Version";
pub const LAMBDA_ALIAS: &str = "AWS::Lambda::Alias";

/// The composite `SnapStartResponse` return value an `AWS::Lambda::Function` publishes and
/// the two members a template reads off it, named by the module that fills them from AWS
/// Lambda's own answer for the function, so each is spelled once in this crate
/// ([`crate::state::provisioning::lambda_function`]).
pub(super) use crate::state::provisioning::lambda_function::{
    SNAP_START_APPLY_ON as LAMBDA_SNAP_START_APPLY_ON,
    SNAP_START_ATTRIBUTE as LAMBDA_SNAP_START_ATTRIBUTE,
    SNAP_START_OPTIMIZATION_STATUS as LAMBDA_SNAP_START_OPTIMIZATION_STATUS,
};

/// The property a function's declaration states its SnapStart setting under, and the
/// `ApplyOn` a declaration that states none asks for: "When set to `PublishedVersions`,
/// Lambda creates a snapshot of the execution environment when you publish a function
/// version" (`SnapStartApplyOn`, whose only other value is `None`), so a function that asks
/// for no snapshot reports `None`.
const SNAP_START_PROPERTY: &str = "SnapStart";
const SNAP_START_APPLY_ON_NONE: &str = "None";

/// What `SnapStartResponse.OptimizationStatus` reads for the FUNCTION itself: the member
/// "indicates whether SnapStart is activated for the specified function version" when a
/// qualified Amazon Resource Name is provided, and this resource is the UNQUALIFIED function,
/// so no snapshot of it is in force (`SnapStartOptimizationStatus`: `On | Off`).
pub(super) const SNAP_START_NOT_OPTIMIZED: &str = "Off";

/// The `ApplyOn` a function's declaration asks for, as the value the stack publishes until
/// AWS Lambda has answered for the function itself: what the declaration states, read as this
/// service reads any scalar property ([`crate::state::scalar_text`]), and the documented
/// default for a declaration that states none.
pub(super) fn declared_snap_start_apply_on(properties: &Value) -> String {
    properties
        .get(SNAP_START_PROPERTY)
        .and_then(|setting| setting.get(LAMBDA_SNAP_START_APPLY_ON))
        .and_then(crate::state::scalar_text)
        .filter(|applied| !applied.is_empty())
        .unwrap_or_else(|| SNAP_START_APPLY_ON_NONE.to_string())
}

/// The ARN of the function a version's or an alias's declaration names, from its
/// `FunctionName` property: "the name or ARN of the Lambda function".
///
/// The property states either, and an alias and a version are addressed by both — so the
/// value is used as the ARN where it already is one, and the function's ARN is built from
/// the name where it is a name, which is what a `Ref` to a function of the same template
/// resolves to ("Ref returns the function name"). `None` for a declaration that names no
/// function, or names one from something this module cannot resolve.
fn lambda_function_arn(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
    region: &str,
) -> Option<String> {
    let reference = properties
        .get("FunctionName")
        .and_then(|value| text(value, scope, 0, budget))
        .filter(|reference| !reference.is_empty())?;
    if reference.starts_with("arn:") {
        return Some(reference);
    }
    Some(::emulator_server::emulator_arn(
        "lambda",
        region,
        &format!("function:{reference}"),
    ))
}

/// An Elastic Load Balancing v2 listener's and listener rule's resource types. Each one's
/// published identifier NESTS inside its parent's ARN, which is what [`nested_elb_arn`]
/// builds and why [`identity_depends_on_another_resource`] names them.
pub const ELB_LISTENER: &str = "AWS::ElasticLoadBalancingV2::Listener";
pub const ELB_LISTENER_RULE: &str = "AWS::ElasticLoadBalancingV2::ListenerRule";

/// The same service's TRUST STORE: the set of CA certificates an HTTPS listener
/// authenticates client certificates against, whose own ARN carries the identifier that
/// service mints for it (`truststore/<name>/<id>`) and is what the type's `Ref` returns.
pub const ELB_TRUST_STORE: &str = "AWS::ElasticLoadBalancingV2::TrustStore";

/// The salts a listener's, a rule's and a trust store's assigned ids are derived under,
/// beside the load balancer's and the target group's (see [`service_assigned_label`]).
pub(super) const ELB_LISTENER_ID_SALT: &str = "elasticloadbalancing/listener-id";
pub(super) const ELB_LISTENER_RULE_ID_SALT: &str = "elasticloadbalancing/listener-rule-id";
pub(super) const ELB_TRUST_STORE_ID_SALT: &str = "elasticloadbalancing/truststore-id";

/// The ARN resource segment a trust store's own ARN carries ahead of its name and the id
/// that service assigned it (`truststore/<name>/<id>`).
pub(super) const ELB_TRUST_STORE_SEGMENT: &str = "truststore";

/// The ARN resource segment of each Elastic Load Balancing v2 resource kind, which is what
/// a nested ARN replaces: a listener's is `listener/app/<lb>/<lb id>/<listener id>` and a
/// rule's `listener-rule/app/<lb>/<lb id>/<listener id>/<rule id>`.
pub(super) const ELB_LOAD_BALANCER_SEGMENT: &str = "loadbalancer";
pub(super) const ELB_LISTENER_SEGMENT: &str = "listener";
pub(super) const ELB_LISTENER_RULE_SEGMENT: &str = "listener-rule";

/// The cluster an ECS service belongs to when its declaration names none. Every ECS
/// `cluster` member documents it: "If you do not specify a cluster, the default cluster is
/// assumed", and that cluster is named `default`.
pub(super) const ECS_DEFAULT_CLUSTER: &str = "default";

/// The ARN of a resource Elastic Load Balancing nests inside another: `parent`'s ARN with
/// `segment` in place of `parent_segment` and `id` appended, which is the form a
/// listener's ARN takes inside its load balancer's and a rule's inside its listener's.
///
/// `None` where `parent` is not an Elastic Load Balancing ARN of the expected kind — the
/// declaration names no parent, or names one this emulator could not resolve — so the
/// nested resource keeps the identity CloudFormation's naming rules gave it rather than
/// one built on a value that is not an ARN.
pub(super) fn nested_elb_arn(
    parent: &str,
    parent_segment: &str,
    segment: &str,
    id: &str,
) -> Option<String> {
    let marker = format!(":{parent_segment}/");
    if !parent.starts_with(&format!("arn:{PARTITION}:elasticloadbalancing:"))
        || !parent.contains(&marker)
    {
        return None;
    }
    Some(format!(
        "{}/{id}",
        parent.replacen(&marker, &format!(":{segment}/"), 1)
    ))
}

/// The cluster NAME an ECS resource's `Cluster` property names: every such member takes
/// "the short name or full Amazon Resource Name (ARN) of the cluster", and a cluster ARN's
/// resource portion is `cluster/<name>`.
pub(super) fn ecs_cluster_name(reference: &str) -> String {
    match reference.rsplit_once(":cluster/") {
        Some((_, name)) => name.to_string(),
        None => reference.to_string(),
    }
}

/// The vector bucket an `AWS::S3Vectors::Index` declaration holds its index in: the
/// `VectorBucketName` it names, or the bucket its `VectorBucketArn` names.
///
/// Those are the two ways Amazon S3 Vectors' own API addresses a vector bucket — "you can
/// either use both the vector bucket name and the index name, or you can use the vector
/// index ARN" is how its reads put it, and `CreateIndex` takes `vectorBucketName` or
/// `vectorBucketArn` — so a declaration spelling either names the same bucket.
///
/// `None` where the declaration names neither, or names one this module could not evaluate:
/// there is then no bucket to nest the index's ARN inside.
pub(super) fn declared_vector_bucket(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> Option<String> {
    let named = properties
        .get("VectorBucketName")
        .and_then(|value| text(value, scope, 0, budget))
        .filter(|name| !name.is_empty());
    if named.is_some() {
        return named;
    }
    properties
        .get("VectorBucketArn")
        .and_then(|value| text(value, scope, 0, budget))
        .as_deref()
        .and_then(vector_bucket_of_arn)
}

/// The bucket name an Amazon S3 Vectors vector-bucket ARN carries:
/// `arn:aws:s3vectors:<region>:<account>:bucket/<name>` names `<name>`.
///
/// `None` for anything that is not one — the resource portion has to be exactly one
/// `bucket/<name>` segment, which is what that model's `VectorBucketArn` pattern fixes — so an
/// index's ARN is never nested inside a value that is not a vector bucket's.
pub(super) fn vector_bucket_of_arn(arn: &str) -> Option<String> {
    crate::state::provisioner::arn_bucket_of(arn, S3VECTORS_BUCKET_SEGMENT)
}

/// The table bucket an `AWS::S3Tables::Table` declares its table in, as its NAME: that type
/// states the bucket by ARN alone (`TableBucketARN`, which is the handle every Amazon S3
/// Tables operation on a table bucket takes), and the table's own ARN nests inside it.
///
/// `None` where the declaration names no bucket, or names one this module could not evaluate:
/// there is then no bucket to nest the table's ARN inside.
pub(super) fn declared_table_bucket(
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
) -> Option<String> {
    properties
        .get(S3TABLES_TABLE_BUCKET_ARN_ATTRIBUTE)
        .and_then(|value| text(value, scope, 0, budget))
        .as_deref()
        .and_then(table_bucket_of_arn)
}

/// The bucket name an Amazon S3 Tables table-bucket ARN carries:
/// `arn:aws:s3tables:<region>:<account>:bucket/<name>` names `<name>`.
///
/// Read through the same ONE reading of a bucket-segmented ARN the vector bucket above is read
/// through ([`crate::state::provisioner::arn_bucket_of`]): a table bucket's ARN and a vector
/// bucket's differ only in the ARN namespace their own services publish, so the two cannot
/// come to read one differently.
pub(super) fn table_bucket_of_arn(arn: &str) -> Option<String> {
    crate::state::provisioner::arn_bucket_of(arn, S3TABLES_BUCKET_SEGMENT)
}

/// A service-assigned identifier of the canonical UUID form, derived from `name` under
/// `domain`.
///
/// Some resource types report an identifier their owning service generates as a UUID (a
/// CloudWatch RUM app monitor's `Id`). The 16 bytes come from a SHA-256 digest of the
/// pair, with byte 6's high nibble set to `4` (the version) and byte 8's two high bits to
/// `10` (the RFC 4122 variant), exactly the layout a version-4 generator writes. It is a
/// function of the resource's own name — itself derived from the stack id and the logical
/// id — so the id is stable across reads and across a later update of the same stack, and
/// two resources of one stack never collide.
pub(super) fn generated_uuid(domain: &str, name: &str) -> String {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    hasher.update(domain.as_bytes());
    hasher.update(b"/");
    hasher.update(name.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&hasher.finalize()[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = ::hex::encode(bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
