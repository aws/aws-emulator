// SPDX-License-Identifier: CC0-1.0

use super::*;

// The properties that address one AWS Elemental MediaPackage v2 resource, which live beside
// the arms that provision those types, so this catalogue and those arms cannot name the same
// member differently.
use crate::state::provisioner::mediapackagev2_resources as mediapackagev2;

/// Whether a REPLACEMENT of this type must delete the resource it replaces BEFORE creating the
/// one that replaces it.
///
/// It is for a type whose owning service cannot hold two of the resource at once: "each subnet
/// in your VPC must be associated with a route table" and with exactly one, so Amazon EC2
/// refuses a second association for a subnet that already has one — on AWS the create-then-
/// delete order is not merely unusual there, it is impossible. CloudFormation therefore deletes
/// such a resource first, whatever its `UpdateReplacePolicy` states: there is no window in
/// which both exist, so the old physical resource cannot be kept while the new one is created.
///
/// Every other type's replacement is create-before-delete, which is the order that keeps the
/// resource it replaces serving its clients until the new one is in force — and the order the
/// deployment's cleanup phase takes the old one down in
/// ([`crate::state::provisioning::reconcile`]).
pub fn replacement_deletes_first(resource_type: &str) -> bool {
    resource_type == EC2_SUBNET_ROUTE_TABLE_ASSOCIATION
        // A TRANSIT GATEWAY ROUTE is the same case: a transit gateway route table holds at
        // most ONE route per destination — a second create for a destination it already routes
        // is refused, one destination having one route — so a replacement that keeps the
        // destination cannot create the new route while the old one is still in the table.
        || resource_type
            == crate::state::provisioning::ec2_transit_gateway_route::EC2_TRANSIT_GATEWAY_ROUTE
        // An Application Signals instrumentation configuration is the same case: one code
        // location holds at most one configuration — a create at a location that already has
        // one is refused as a conflict ("If a configuration already exists for the same
        // service, environment, signal type, and location, this operation returns a conflict
        // instead of overwriting it") — so a replacement that keeps the location cannot create
        // the new record while the old one is there.
        || resource_type == APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG
        // A METRIC FILTER is the case where both resources existing at once would be wrong
        // rather than refused: a metric filter PUBLISHES a metric from the events of its group
        // that match it, so for the window in which the filter it replaces is still on the
        // group both of them would match the same events and publish the same transformation
        // twice. CloudFormation therefore takes the filter it replaces off the group before
        // putting the one that replaces it on, so no datapoint is ever counted by two filters
        // of one logical resource.
        || resource_type == crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER
        // An Agent Registry REGISTRY is the case where the NAME is what the service cannot hold
        // twice: a registry's name identifies it within the account, so a second registry cannot
        // take a name a live registry already holds — and a declaration that STATES the name
        // keeps it across the replacement, there being no generated name for the replacement to
        // be given instead ([`crate::state::replacing_update::rename_replacements`]). So the
        // replacement would have to be created under a name the registry it replaces still
        // holds, which that service refuses: the registry is taken down first, and the create
        // that follows is one it admits.
        || resource_type == crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY
}

/// The properties of this type a resource cannot take a NEW VALUE for while it goes on
/// existing — the ones the resource and property types reference publishes with "Update
/// requires: `Replacement`" — BESIDE the name, which is in that position for every type
/// whose owning service cannot rename the resource ([`name_is_create_only`]) and is read
/// from the declaration rather than catalogued.
///
/// A resource is created with such a property and nothing changes it afterwards: an IAM
/// access key belongs to the user `CreateAccessKey` minted it for and carries the `Serial`
/// the template rotates it with ("incrementing this value notifies CloudFormation that you
/// want to rotate your access key… CloudFormation will replace the AccessKey resource with
/// a new access key"), so a declaration that states either differently asks for a DIFFERENT
/// resource — which CloudFormation replaces rather than updates.
///
/// A type with no entry has none beyond its name, so the name alone decides whether a
/// re-deploy means the same resource ([`super::declared_name`]).
///
/// The parts of a COMPOSITE primary identifier are in that position by construction
/// ([`composite_identity_properties`]): the resource IS the binding those values name, so
/// stating one of them differently asks for a different resource.
pub fn replacement_properties(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        // An AWS IoT OTA UPDATE keeps everything its create fixed: that service publishes no
        // call that edits one at all — `CreateOTAUpdate`, `GetOTAUpdate`, `ListOTAUpdates` and
        // `DeleteOTAUpdate` are the whole of what it offers for one — so a declaration
        // restating its targets, its files, its protocols, its role or any of its job
        // configurations asks for an update this stack can only make by creating it again. Its
        // `Tags` are the one property an update that exists takes a new value for, through that
        // service's own tagging calls.
        crate::state::provisioning::iot_ota_resources::IOT_OTA_UPDATE => {
            crate::state::provisioning::iot_ota_resources::OTA_UPDATE_REPLACEMENT_PROPERTIES
        }
        // A CodeDeploy APPLICATION keeps the COMPUTE PLATFORM it was created for:
        // `UpdateApplication`'s input carries the application's name and a new name for it and
        // NOTHING else (`smithy_query(query="operation",operation="UpdateApplication")`), so a
        // declaration restating the platform asks for an application this stack can only make by
        // creating it again. Its `Tags` are the one property an application that exists takes a
        // new value for, through that service's own tagging calls
        // ([`crate::state::provisioner::codedeploy_in_place`]).
        CODEDEPLOY_APPLICATION => &["ComputePlatform"],
        // An AWS Deadline Cloud LICENCE ENDPOINT keeps the network it was stood up in: that
        // service publishes no call that edits one at all — `CreateLicenseEndpoint`,
        // `GetLicenseEndpoint`, `ListLicenseEndpoints` and `DeleteLicenseEndpoint` are the whole
        // of what it offers for one (`smithy_query(query="list_operations")` names no
        // `UpdateLicenseEndpoint`) — so a declaration restating the VPC, the subnets or the
        // security groups asks for an endpoint this stack can only make by creating it again.
        // Its `Tags` are the one property an endpoint that exists takes a new value for, through
        // that service's own tagging calls.
        crate::state::provisioner::deadline_resources::DEADLINE_LICENSE_ENDPOINT => {
            &["SecurityGroupIds", "SubnetIds", "VpcId"]
        }
        // A METERED PRODUCT keeps both halves of the binding it IS: `PutMeteredProduct` binds one
        // published product to one licence endpoint and `DeleteMeteredProduct` unbinds it, that
        // service publishing no call that re-points either side, so a declaration restating the
        // endpoint or the product asks for a DIFFERENT metered product.
        crate::state::provisioner::deadline_resources::DEADLINE_METERED_PRODUCT => {
            crate::state::provisioner::deadline_resources::METERED_PRODUCT_IDENTITY
        }
        // A DEPLOYMENT GROUP keeps the APPLICATION it belongs to: that pair is what identifies
        // one, every call of that service on a group takes the application beside the group's
        // name, and `UpdateDeploymentGroup` takes the application only to ADDRESS the group —
        // so a declaration naming another application asks for a DIFFERENT group. Every other
        // property of the type is a member of that call and is applied where the group stands.
        CODEDEPLOY_DEPLOYMENT_GROUP => &["ApplicationName"],
        // A DEPLOYMENT CONFIGURATION keeps everything its create fixed: CodeDeploy publishes no
        // call that edits one at all (`CreateDeploymentConfig` and `DeleteDeploymentConfig` are
        // the whole of what it offers for one), so a declaration restating its platform, its
        // host minimum, its traffic routing or its zonal configuration asks for a configuration
        // this stack can only make by creating it again.
        CODEDEPLOY_DEPLOYMENT_CONFIG => &[
            "ComputePlatform",
            "MinimumHealthyHosts",
            "TrafficRoutingConfig",
            "ZonalConfig",
        ],
        // An IAM Identity Center identity-store GROUP keeps the store it lives in: every call
        // of that API on a group takes the `IdentityStoreId` beside the group's own id, so a
        // declaration naming another store asks for a DIFFERENT group. `UpdateGroup` takes the
        // display name and the description, which are the type's other two properties.
        crate::state::provisioning::identitystore_resources::IDENTITYSTORE_GROUP => {
            &["IdentityStoreId"]
        }
        // A MEMBERSHIP keeps everything: the resource IS the binding its three properties name,
        // and that API publishes no call that re-points one — `CreateGroupMembership` and
        // `DeleteGroupMembership` are all there is — so a declaration restating the store, the
        // group or the member asks for a different membership.
        crate::state::provisioning::identitystore_resources::IDENTITYSTORE_GROUP_MEMBERSHIP => {
            &["GroupId", "IdentityStoreId", "MemberId"]
        }
        // An AWS Serverless Application Repository APPLICATION keeps the license it was
        // published with: `UpdateApplication`'s input carries the author, the description, the
        // home page, the labels and the readme and NOTHING else, so a declaration restating the
        // licence document or the SPDX identifier it matches asks for an application this stack
        // can only make by publishing it again.
        crate::state::provisioner::serverlessrepo_applications::SERVERLESSREPO_APPLICATION => {
            &["LicenseUrl", "SpdxLicenseId"]
        }
        // An Amazon Connect Cases TEMPLATE keeps the DOMAIN it lives in: every call of that
        // service on a template binds the domain as its URI label beside the template's own
        // id, so a declaration naming another domain asks for a DIFFERENT template.
        // `UpdateTemplate` takes every other property of the type.
        crate::state::provisioner::cases_resources::CASES_TEMPLATE => {
            &[crate::state::provisioner::cases_resources::DOMAIN_ID_PROPERTY]
        }
        // A CASE keeps the domain it lives in for the same reason, and the TEMPLATE it was
        // created from besides: `UpdateCase` takes a case's field values, its title, its status,
        // the customer profile it is about and the entity that performed the edit, and nothing
        // else (`smithy_query(query="operation",operation="UpdateCase")`), so a declaration
        // restating the template — by its id or by its name, the two forms the create takes it
        // in — or the tag set only its create carries, asks for a different case. (The type
        // declares no name of its own, so [`name_is_create_only`] has nothing to catch here.)
        crate::state::provisioner::cases_resources::CASES_CASE => &[
            crate::state::provisioner::cases_resources::DOMAIN_ID_PROPERTY,
            "Tags",
            crate::state::provisioner::cases_resources::TEMPLATE_ID_PROPERTY,
            "TemplateName",
        ],
        // A RELATED ITEM keeps everything its association fixed: that service publishes no
        // call that re-points or re-words an item that exists, so a declaration restating the
        // case it hangs off, its type, its content or the entity that associated it asks for a
        // DIFFERENT item, which CloudFormation replaces. (It declares no name of its own
        // either.)
        crate::state::provisioner::cases_resources::CASES_RELATED_ITEM => &[
            crate::state::provisioner::cases_resources::CASE_ID_PROPERTY,
            "Content",
            crate::state::provisioner::cases_resources::DOMAIN_ID_PROPERTY,
            "PerformedBy",
            "Type",
        ],
        // An AWS Glue DataBrew PROJECT keeps the dataset it acts upon and the recipe it
        // develops: `UpdateProject` takes a project's `Sample` and `RoleArn` and nothing else
        // (`smithy_query(query="operation",operation="UpdateProject")`), so a declaration naming
        // another dataset or another recipe asks for a project this stack can only make by
        // creating it.
        crate::state::provisioner::databrew_resources::DATABREW_PROJECT => {
            &["DatasetName", "RecipeName"]
        }
        // A JOB keeps the TYPE it was created as — the property that decides which of that
        // service's two job creates made it, and a member neither update carries — together with
        // the dataset it acts upon, the project it belongs to and the recipe it runs:
        // `UpdateProfileJob` takes no `DatasetName`, and `UpdateRecipeJob` takes neither the
        // dataset, the project nor the recipe reference, so a declaration restating one of them
        // asks for a job this stack can only make by creating it.
        crate::state::provisioner::databrew_resources::DATABREW_JOB => {
            &["DatasetName", "ProjectName", "Recipe", "Type"]
        }
        // A RULESET keeps the dataset it is associated with: `UpdateRuleset` takes a ruleset's
        // `Description` and `Rules` alone, so a declaration naming another `TargetArn` asks for a
        // ruleset this stack can only make by creating it.
        crate::state::provisioner::databrew_resources::DATABREW_RULESET => &["TargetArn"],
        // An Amazon EKS CLUSTER keeps what only `CreateCluster` settles
        // ([`crate::state::provisioner::eks_cluster_in_place::EKS_CLUSTER_REPLACEMENT_PROPERTIES`]):
        // the role its control plane assumes, the envelope encryption of its secrets, the
        // self-managed add-on bootstrap, the Outpost it sits on, its hybrid remote networks and
        // the address families its Kubernetes services are assigned from. A declaration
        // restating one of them asks for a cluster this stack can only make by creating it.
        EKS_CLUSTER => {
            crate::state::provisioner::eks_cluster_in_place::EKS_CLUSTER_REPLACEMENT_PROPERTIES
        }
        // An Amazon EKS CAPABILITY keeps the cluster it runs for and WHICH kind of capability
        // it is: both are fixed by `CreateCapability` — the cluster is the URI label of every
        // call on one and `UpdateCapability` takes no `type` member at all — so a declaration
        // restating either asks for a DIFFERENT capability, which CloudFormation replaces.
        // (Its name is create-only for every type whose service cannot rename the resource,
        // which [`name_is_create_only`] catches.) A cluster CERTIFICATE AUTHORITY keeps the
        // cluster it is appended to for the same reason.
        crate::state::provisioner::eks_capabilities::EKS_CAPABILITY => {
            crate::state::provisioner::eks_capabilities::EKS_CAPABILITY_REPLACEMENT_PROPERTIES
        }
        crate::state::provisioner::eks_capabilities::EKS_CERTIFICATE_AUTHORITY => {
            crate::state::provisioner::eks_capabilities::EKS_CERTIFICATE_AUTHORITY_REPLACEMENT_PROPERTIES
        }
        // An Application Insights application IS the monitoring of one resource group: that
        // group is what the application is keyed by, every call on one takes it, and
        // `UpdateApplication` carries no member for it — so a declaration naming another group
        // asks for a DIFFERENT application, which CloudFormation replaces. (The type declares no
        // name of its own, so [`name_is_create_only`] has nothing to catch here.)
        APPLICATION_INSIGHTS_APPLICATION => &["ResourceGroupName"],
        // An Amazon EC2 Auto Scaling SCALING POLICY keeps the GROUP it steers: every call of
        // that service on a policy takes the group beside the policy's name, `PutScalingPolicy`
        // fixes it ("the name of the Auto Scaling group"), and a policy on another group is
        // another policy — the group it was on would keep the one this resource put there. So a
        // declaration naming another group asks for a DIFFERENT policy, which CloudFormation
        // replaces, while every other property of the type is one that upsert applies IN PLACE,
        // the policy keeping the ARN it was created with. (The policy's NAME is not catalogued
        // here: it is read off the declaration by [`name_is_create_only`], as every name
        // property is.)
        crate::state::provisioner::auto_scaling_policies::AUTOSCALING_SCALING_POLICY => {
            &["AutoScalingGroupName"]
        }
        // A CodeArtifact PACKAGE GROUP is identified by the PATTERN it matches, inside the
        // domain that holds it: `CreatePackageGroup` fixes all three — `UpdatePackageGroup`
        // takes a group's contact information and description and no member for any of them —
        // so a declaration stating a different pattern, domain or domain owner asks for a
        // DIFFERENT group, which CloudFormation replaces. (The type declares no name of its
        // own, so [`name_is_create_only`] has nothing to catch here.)
        crate::state::provisioner::codeartifact_package_groups::CODEARTIFACT_PACKAGE_GROUP => {
            &["Pattern", "DomainName", "DomainOwner"]
        }
        IAM_ACCESS_KEY => &["Serial", "UserName"],
        // An Amazon AppStream 2.0 APP BLOCK keeps everything its create fixed: that service
        // publishes no call that changes an app block that exists, so a declaration restating
        // its description, display name, source location, either script or its packaging asks
        // for a DIFFERENT app block, which CloudFormation replaces. Its TAG SET is NOT among
        // them: that service changes a live resource's tags through its own
        // `TagResource`/`UntagResource`, which the deployment calls for the app block the stack
        // already has ([`crate::state::provisioner::appstream_estate`]).
        crate::state::provisioner::appstream_estate::APPSTREAM_APP_BLOCK => &[
            "Description",
            "DisplayName",
            "PackagingType",
            "PostSetupScriptDetails",
            "SetupScriptDetails",
            "SourceS3Location",
        ],
        // An APPLICATION keeps the instance families and platforms it was created for —
        // `UpdateApplication` carries a member for neither. Every other property of the type is
        // one that update applies IN PLACE, the application keeping the ARN it was created with,
        // and its tags are reconciled by that service's own tagging calls as an app block's are.
        crate::state::provisioner::appstream_estate::APPSTREAM_APPLICATION => {
            &["InstanceFamilies", "Platforms"]
        }
        // A USER keeps the names and the welcome-message action its create stated: that service
        // publishes no call that changes a pool identity at all, so a declaration restating one
        // asks for a DIFFERENT user. (The identity parts of this type and of the two BINDINGS
        // are create-only by construction, as the note above says, and a binding's
        // `SendEmailNotification` is the one remaining member of its own create.)
        crate::state::provisioner::appstream_estate::APPSTREAM_USER => {
            &["FirstName", "LastName", "MessageAction"]
        }
        crate::state::provisioner::appstream_estate::APPSTREAM_STACK_USER_ASSOCIATION => {
            &["SendEmailNotification"]
        }
        // The `AWS::NetworkManager::*` objects keep what their own `Update…` takes no member
        // for. A link keeps the SITE it sits at (`UpdateLink` takes a link's description, type,
        // bandwidth and provider and nothing else) and a connection keeps the two DEVICES it
        // joins (`UpdateConnection` takes the links and the description alone), so a declaration
        // re-pointing one asks for a DIFFERENT object, which CloudFormation replaces. Every one
        // of the five keeps its TAG SET for the same reason: that service changes a live
        // object's tags through its own `TagResource`/`UntagResource`, which no arm of this
        // catalogue calls yet, so a changed tag set replaces the object rather than being
        // reported as applied where nothing applied it. (Each type's identity parts are
        // create-only by construction, as the note above says, and the three BINDINGS have no
        // update at all — a customer gateway association's device and link are its whole
        // remaining content.)
        crate::state::provisioner::network_manager::NETWORKMANAGER_GLOBAL_NETWORK
        | crate::state::provisioner::network_manager::NETWORKMANAGER_SITE
        | crate::state::provisioner::network_manager::NETWORKMANAGER_DEVICE => &["Tags"],
        crate::state::provisioner::network_manager::NETWORKMANAGER_LINK => {
            &[crate::state::provisioner::network_manager::SITE_ID, "Tags"]
        }
        crate::state::provisioner::network_manager::NETWORKMANAGER_CONNECTION => &[
            "ConnectedDeviceId",
            crate::state::provisioner::network_manager::DEVICE_ID,
            "Tags",
        ],
        crate::state::provisioner::network_manager::NETWORKMANAGER_CUSTOMER_GATEWAY_ASSOCIATION => {
            &[
                crate::state::provisioner::network_manager::DEVICE_ID,
                crate::state::provisioner::network_manager::LINK_ID,
            ]
        }
        // An `AWS::Budgets::Budget` keeps the NOTIFICATIONS it was created with: AWS Budgets
        // attaches them with the budget (`CreateBudget$NotificationsWithSubscribers`) and
        // `UpdateBudget` carries no member for them at all — a notification that exists is
        // changed by that service's own notification calls — so a declaration stating a
        // different set asks for a budget created with it, which CloudFormation replaces. (The
        // budget's NAME is in that position through [`name_is_create_only`], and its
        // `ResourceTags` are reconciled in place by the arm that owns the type.)
        crate::state::provisioner::budgets::BUDGETS_BUDGET => {
            &[crate::state::provisioner::budgets::NOTIFICATIONS_PROPERTY]
        }
        // An `AWS::Budgets::BudgetsAction` keeps the BUDGET it hangs off and its ACTION TYPE:
        // every call of that service on an action binds the budget as one of the three values
        // that address it, and `UpdateBudgetAction` takes no member for either the budget or
        // the `ActionType` — so a declaration restating one asks for a DIFFERENT action, which
        // CloudFormation replaces. (The type declares no name of its own, so
        // [`name_is_create_only`] has nothing to catch here, and every other property of it is
        // a member of that update.)
        crate::state::provisioner::budgets::BUDGETS_ACTION => &[
            crate::state::provisioner::budgets::ACTION_BUDGET_NAME_PROPERTY,
            crate::state::provisioner::budgets::ACTION_TYPE_PROPERTY,
        ],
        // An ARC REGION SWITCH plan keeps the switch it DESCRIBES: the two Regions traffic
        // moves between, the recovery approach it takes and the Region the application normally
        // runs in are all `create-and-read` in that service's own model, and `UpdatePlan` takes
        // no member for any of them — so a declaration restating one asks for a DIFFERENT plan,
        // which CloudFormation replaces. (Its `Name` is in that position through
        // [`name_is_create_only`], and every other property of the type is a member of that
        // update.)
        crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN => {
            crate::state::provisioner::arc_region_switch_plans::PLAN_REPLACEMENT_PROPERTIES
        }
        // An AWS CodeConnections CONNECTION keeps the provider it talks to and the host it is
        // installed on: that service publishes no call that reconfigures a connection at all
        // (`smithy_query(query="digest")` on its model lists a create, a read, a list and a
        // delete and no update), so a declaration restating either asks for a DIFFERENT
        // connection, which CloudFormation replaces. (Its `ConnectionName` is in that position
        // through [`name_is_create_only`], and its `Tags` are reconciled in place by the arm
        // that owns the type.)
        crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_CONNECTION => {
            crate::state::provisioner::codeconnections_resources::CONNECTION_REPLACEMENT_PROPERTIES
        }
        // A connection of that API's earlier endpoint keeps the same two: that endpoint publishes
        // no update of a connection either.
        crate::state::provisioner::codestarconnections_resources::CODESTARCONNECTIONS_CONNECTION => {
            crate::state::provisioner::codeconnections_resources::CONNECTION_REPLACEMENT_PROPERTIES
        }
        // A HOST keeps the provider installed on it: `UpdateHost` carries the host's
        // `ProviderEndpoint` and `VpcConfiguration` and no member for its provider type — so a
        // declaration restating that asks for a DIFFERENT host, which CloudFormation replaces.
        // (Its `Name` is in that position through [`name_is_create_only`], and the other two
        // properties are members of that update.)
        crate::state::provisioner::codeconnections_resources::CODECONNECTIONS_HOST => {
            crate::state::provisioner::codeconnections_resources::HOST_REPLACEMENT_PROPERTIES
        }
        // An IAM INSTANCE PROFILE keeps the PATH it was created under: that path is part of
        // the profile's ARN, and the only calls IAM publishes on a profile that exists put a
        // role in it, take a role out of it or read it — none of them moves a profile to
        // another path — so a declaration stating a different one asks for a DIFFERENT
        // profile, which CloudFormation replaces. (Its NAME is in that position through
        // [`name_is_create_only`], and the `Roles` it carries is the type's one
        // no-interruption property, applied to the profile in place by the arm that owns it:
        // `crate::state::provisioner::iam_identities`'s
        // `INSTANCE_PROFILE_IN_PLACE_PROPERTIES`.)
        crate::state::provisioner::IAM_INSTANCE_PROFILE => &["Path"],
        // An IAM ROLE keeps the PATH it was created under, for the same reason: the path is
        // part of the role's ARN, `CreateRole` is the only call that sets it, and `UpdateRole`
        // takes a role's description and its maximum session length and NOTHING else — IAM
        // publishes no call that moves a role to another path — so a declaration stating a
        // different one asks for a DIFFERENT role, which CloudFormation replaces. (Its
        // `RoleName` is in that position through [`name_is_create_only`], and every other
        // property of the type is one the arm that owns it applies to the role in place:
        // `crate::state::provisioner::iam_identities`'s `ROLE_IN_PLACE_PROPERTIES`.)
        crate::state::provisioner::IAM_ROLE => &["Path"],
        // An IAM MANAGED POLICY keeps its PATH and its DESCRIPTION: the path is part of the
        // policy's ARN and `CreatePolicy` is the only call that takes either — the calls IAM
        // publishes on a policy that exists write a new VERSION of its document, set which
        // version is in force, attach or detach it and delete it, and none of them moves a
        // policy to another path or re-words it — so a declaration stating either differently
        // asks for a DIFFERENT policy, which CloudFormation replaces. (Its
        // `ManagedPolicyName` is in that position through [`name_is_create_only`], and the
        // document and the three attachment lists are what the arm that owns it applies to the
        // policy in place: `crate::state::provisioner::iam_identities`'s
        // `MANAGED_POLICY_IN_PLACE_PROPERTIES`.)
        crate::state::provisioner::IAM_MANAGED_POLICY => &["Description", "Path"],
        // An Amazon EventBridge PIPE keeps the SOURCE it reads: `CreatePipe$Source` is
        // `create-and-read` in that service's own model and `UpdatePipe` takes no `Source`
        // member at all — EventBridge Pipes publishes no call that re-points a pipe at another
        // source (`smithy_query(query="operation",operation="CreatePipe,UpdatePipe")`) — so a
        // declaration naming another source asks for a DIFFERENT pipe, which CloudFormation
        // replaces rather than leaving the pipe reading the source it was created against.
        // (Its `Name` is in that position through [`name_is_create_only`], and every other
        // property of the type — the source's own parameters included — is a member of that
        // update.)
        PIPES_PIPE => &["Source"],
        // An Amazon SNS SUBSCRIPTION IS the delivery of one topic's notifications to one
        // endpoint over one protocol: `Subscribe` fixes the topic, the protocol, the endpoint
        // and the Region the topic resides in, and the one call that changes a subscription
        // afterwards (`SetSubscriptionAttributes`) takes a single ATTRIBUTE of it — Amazon SNS
        // publishes no call that moves a subscription to another topic, protocol or endpoint.
        // So a declaration restating any of them asks for a DIFFERENT subscription, which
        // CloudFormation replaces by subscribing the new one and unsubscribing the one it
        // replaced; every other property of the type is one of those attributes, so a change
        // to it reaches the subscription in place
        // (`crate::state::provisioner::SUBSCRIPTION_ATTRIBUTE_PROPERTIES`). The list is that
        // arm's own, so the preview and the deployment cannot disagree about which change
        // replaces a subscription. (The type declares no name of its own, so
        // [`name_is_create_only`] has nothing to catch here.)
        SNS_SUBSCRIPTION => crate::state::provisioner::SUBSCRIPTION_IDENTITY_PROPERTIES,
        // The property that DESIGNATES the FIFO variant of a queue or a topic is fixed when
        // the owning service creates it: "You can provide this attribute only during queue
        // creation. You can't change it for an existing queue" (`CreateQueue`'s `FifoQueue`),
        // and `SetQueueAttributes` takes every settable attribute EXCEPT that one — Amazon SQS
        // publishes no call that converts a queue between standard and FIFO, and Amazon SNS
        // none that converts a topic. So a declaration that states — or stops stating — the
        // designator asks for a DIFFERENT queue or topic, which CloudFormation replaces: the
        // new resource is created and the one it replaces deleted, rather than a change sent to
        // an attribute that service refuses.
        //
        // The two types are exactly the ones whose variant a declaration designates
        // ([`fifo_variant_property`], the one reading of which property that is — the suffix a
        // generated name needs is computed from the same answer), so the two arms below and
        // that reading cannot name different properties.
        SQS_QUEUE => &["FifoQueue"],
        SNS_TOPIC => &["FifoTopic"],
        // A pull through cache rule keeps the UPSTREAM it caches from: `upstreamRegistry`,
        // `upstreamRegistryUrl` and `upstreamRepositoryPrefix` are members of
        // `CreatePullThroughCacheRule` and of no member of `UpdatePullThroughCacheRule` — which
        // takes a rule's prefix with a new credential secret and custom role and nothing else —
        // so a declaration restating any of them asks for a DIFFERENT rule, which
        // CloudFormation replaces. (Its prefix is in that position through
        // [`name_is_create_only`].)
        crate::state::provisioning::ecr_pull_through_cache_rule::ECR_PULL_THROUGH_CACHE_RULE => {
            &[
                "UpstreamRegistry",
                "UpstreamRegistryUrl",
                "UpstreamRepositoryPrefix",
            ]
        }
        // A state machine's WORKFLOW TYPE is fixed when Step Functions makes it: "determines
        // whether a Standard or Express state machine is created", `CreateStateMachine` takes
        // it and `UpdateStateMachine` carries no member for it — that call takes the
        // definition, the role and the logging, tracing and encryption configurations
        // (`smithy_query(query="operation",operation="CreateStateMachine,UpdateStateMachine")`)
        // — so a declaration stating another type asks for a DIFFERENT machine, which
        // CloudFormation replaces. (Its NAME is in that position through
        // [`name_is_create_only`], and the properties beside these two are that update call's
        // own members, applied in place by
        // [`crate::state::provisioning::step_functions_state_machine`], which reads this
        // catalogue rather than carrying a second one.)
        STEP_FUNCTIONS_STATE_MACHINE => &["StateMachineType"],
        // A published state machine VERSION keeps everything it was published with: it is the
        // snapshot `PublishStateMachineVersion` took of the machine, and Step Functions
        // publishes no call that edits one — so a declaration restating any property asks for a
        // DIFFERENT version, which CloudFormation replaces by publishing one
        // ([`crate::state::provisioning::step_functions_versions_and_aliases`]). (An ALIAS
        // needs no entry: its description and its routing configuration are
        // `UpdateStateMachineAlias`' own members, so a change to either reaches the alias in
        // place, and its NAME is in this position through [`name_is_create_only`].)
        crate::state::provisioning::step_functions_versions_and_aliases::STEP_FUNCTIONS_STATE_MACHINE_VERSION => {
            &["Description", "StateMachineArn", "StateMachineRevisionId"]
        }
        // An Amazon Athena SAVED QUERY keeps everything it was saved with: `CreateNamedQuery`
        // takes the database, the SQL and the workgroup, and the one call that changes a query
        // afterwards (`UpdateNamedQuery`) takes the query's id with a new name, description and
        // query string and NO database or workgroup — Athena publishes no call that moves a
        // saved query to another database or workgroup. So a declaration restating any of them
        // asks for a DIFFERENT query, which CloudFormation replaces; the resource and property
        // types reference publishes every property of this type with "Update requires:
        // Replacement", and a replacement is how this emulator applies a change to one
        // ([`crate::state::provisioning::athena_resources`]). (Its NAME is in that position
        // through [`name_is_create_only`].)
        crate::state::provisioning::athena_resources::ATHENA_NAMED_QUERY => {
            &["Database", "Description", "QueryString", "WorkGroup"]
        }
        // A MemoryDB parameter group's engine FAMILY and its description are fixed when
        // Amazon MemoryDB makes it: both are members of `CreateParameterGroup`, and the one
        // call that changes a group afterwards (`UpdateParameterGroup`) takes nothing but
        // the group's parameter values — so a declaration restating either asks for a
        // different group, which CloudFormation replaces. (A subnet group needs no entry:
        // both of its properties beside the name are `UpdateSubnetGroup`'s own members.)
        MEMORYDB_PARAMETER_GROUP => &["Description", "Family"],
        // An Amazon S3 Tables TABLE keeps the place and the shape it was created with: the
        // table bucket and the namespace are the labels `CreateTable` is bound to, the open
        // table format is that create's `format` member, and the metadata the create writes —
        // or the switch that asks for a table without any — is the table's first metadata
        // file. No call of that service moves a table to another bucket or namespace, changes
        // its format or rewrites the metadata a create laid down (`UpdateTableMetadataLocation`
        // points a table at a file an engine wrote, which is not the declaration's to state),
        // so a declaration restating any of them asks for a DIFFERENT table, which
        // CloudFormation replaces. (Its maintenance configurations are each applied by a put
        // of that service's own, so a change to either reaches the table in place; its NAME is
        // in this position through [`name_is_create_only`].)
        S3TABLES_TABLE => &[
            S3TABLES_TABLE_BUCKET_ARN_ATTRIBUTE,
            S3TABLES_NAMESPACE_PROPERTY,
            crate::state::provisioner::s3_table_buckets::S3TABLES_OPEN_TABLE_FORMAT,
            crate::state::provisioner::s3_table_buckets::S3TABLES_ICEBERG_METADATA,
            crate::state::provisioner::s3_table_buckets::S3TABLES_WITHOUT_METADATA,
        ],
        // An `AWS::LakeFormation::DataCellsFilter` keeps the CELLS it was created selecting:
        // the resource provider of that type publishes no update handler at all, every
        // property of it carrying "Update requires: `Replacement`" — so a declaration
        // restating the row predicate or either way of naming columns asks for a DIFFERENT
        // filter, which CloudFormation replaces. (The four values that identify one are in
        // that position by construction, being the parts of its composite identifier.)
        crate::state::provisioner::lake_formation_data_cells_filters::LAKEFORMATION_DATA_CELLS_FILTER => {
            crate::state::provisioner::lake_formation_data_cells_filters::DATA_CELLS_FILTER_SELECTION
        }
        // A BACKUP VAULT keeps the KMS key AWS Backup encrypts it under: `EncryptionKeyArn`
        // is a member of `CreateBackupVault` and of no call that changes a vault — that
        // service publishes no `UpdateBackupVault` at all — so a declaration restating it
        // asks for a DIFFERENT vault, which CloudFormation replaces. (Its three remaining
        // configurations — the lock, the resource policy and the notifications — are each
        // applied by a call of that service's own, so a change to any of them reaches the
        // vault in place; its NAME is in this position through [`name_is_create_only`], and
        // its tags through that service's own tagging calls.)
        BACKUP_VAULT => &["EncryptionKeyArn"],
        // A LOGICALLY AIR-GAPPED vault keeps the retention window it was created with: an
        // air-gapped vault is immutable from the instant it exists — its `MinRetentionDays` and
        // `MaxRetentionDays` are members of `CreateLogicallyAirGappedBackupVault` and of no call
        // that changes a vault, that service publishing no update for one at all — so a
        // declaration restating either asks for a DIFFERENT vault, which CloudFormation
        // replaces. (Its resource policy and its notifications are each applied by a call of
        // that service's own, so a change to either reaches the vault in place; its NAME is in
        // this position through [`name_is_create_only`], and its tags travel through that
        // service's own tagging calls.)
        crate::state::provisioner::backup_resources::BACKUP_LOGICALLY_AIR_GAPPED_BACKUP_VAULT => {
            &["MaxRetentionDays", "MinRetentionDays"]
        }
        // A RESTORE TESTING SELECTION keeps the plan it belongs to and the TYPE of protected
        // resource it tests: `ProtectedResourceType` is a member of
        // `CreateRestoreTestingSelection`'s body and of no member of
        // `UpdateRestoreTestingSelection` — "each protected resource type can have one single
        // value" — so a declaration restating it asks for a DIFFERENT selection, which
        // CloudFormation replaces. (The plan's name and the selection's own are in that position
        // by construction, being the two parts of its composite identifier.)
        crate::state::provisioner::backup_resources::BACKUP_RESTORE_TESTING_SELECTION => {
            &["ProtectedResourceType"]
        }
        // A LEGAL HOLD keeps everything it was placed with: AWS Backup publishes no update of a
        // hold at all — a hold that exists can only be RELEASED — so a declaration restating its
        // title, its description, the recovery points it selects or the window a released hold's
        // record is kept for asks for a DIFFERENT hold, which CloudFormation replaces. (Its tags
        // travel through that service's own tagging calls, and its identity, its ARN and its
        // state are read-only.)
        crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD => {
            crate::state::provisioner::backup_legal_holds::BACKUP_LEGAL_HOLD_CREATE_ONLY_PROPERTIES
        }
        // A MediaConvert queue keeps the PRICING PLAN it was created with: `pricingPlan` is a
        // member of `CreateQueue` and of no member of `UpdateQueue` — which takes a queue's
        // description, status, concurrency and reservation plan and no pricing plan at all
        // (`smithy_query(query="operation",operation="CreateQueue,UpdateQueue")`) — so a
        // declaration restating it asks for a different queue, which CloudFormation replaces.
        // (Its NAME is in that position through [`name_is_create_only`], as a job template's
        // and a preset's are; every other property of the three is a member of that type's own
        // update.)
        MEDIACONVERT_QUEUE => &["PricingPlan"],
        // A MediaConnect FLOW keeps what it was made as: the zone it was created in, the SOURCE
        // it ingests, the media streams it carries and the VPC interfaces it reaches are members
        // of `CreateFlow` and of no member of `UpdateFlow` — which takes a flow's failover,
        // maintenance, monitoring, NDI and encoding settings and its size and nothing else
        // (`smithy_query(query="operation",operation="CreateFlow,UpdateFlow")`) — so a
        // declaration restating one of them asks for a DIFFERENT flow, which CloudFormation
        // replaces. (Its NAME is in that position through [`name_is_create_only`].)
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW => {
            &["AvailabilityZone", "MediaStreams", "Source", "VpcInterfaces"]
        }
        // A resource ATTACHED to a flow keeps the FLOW it is attached to: that flow is the
        // `@httpLabel` of every call on the resource, so a declaration naming another flow
        // describes a resource of that flow rather than this one. A MEDIA STREAM keeps its
        // `MediaStreamId` too — "a unique identifier for the media stream", which
        // `UpdateFlowMediaStream` takes no member for.
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_SOURCE
        | crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_OUTPUT => {
            &["FlowArn"]
        }
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_MEDIA_STREAM => {
            &["FlowArn", "MediaStreamId"]
        }
        // A VPC INTERFACE is not changed at all: MediaConnect publishes no update of one, so every
        // property of a declaration that restates anything asks for an interface this stack can
        // only make by creating it.
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_FLOW_VPC_INTERFACE => {
            &["FlowArn", "NetworkInterfaceType", "RoleArn", "SecurityGroupIds", "SubnetId"]
        }
        // So is a GATEWAY: that service publishes no update of a gateway, and its own
        // documentation says the name "can not be modified after the gateway is created".
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_GATEWAY => {
            &["EgressCidrBlocks", "Networks"]
        }
        // The ROUTER estate keeps the Region it lives in and, for an input and an output, the
        // Availability Zone it was placed in: each is a member of that type's create and of no
        // member of its update, which takes the resource's name and settings alone
        // (`smithy_query(query="operation",operation="CreateRouterInput,UpdateRouterInput,\
        // CreateRouterOutput,UpdateRouterOutput,CreateRouterNetworkInterface,\
        // UpdateRouterNetworkInterface,RegisterSourceEndpoint,UpdateSourceEndpoint")`).
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_ROUTER_NETWORK_INTERFACE
        | crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_SOURCE_ENDPOINT => {
            &["RegionName"]
        }
        crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_ROUTER_INPUT
        | crate::state::provisioning::mediaconnect_resources::MEDIACONNECT_ROUTER_OUTPUT => {
            &["AvailabilityZone", "RegionName"]
        }
        // A MediaLive CLUSTER keeps the kind of cluster it is and the role its instances assume:
        // `clusterType` and `instanceRoleArn` are members of `CreateCluster` and of no member of
        // `UpdateCluster` — which takes a cluster's name and network settings and nothing else
        // (`smithy_query(query="operation",operation="CreateCluster,UpdateCluster")`) — so a
        // declaration restating one asks for a different cluster, which CloudFormation replaces.
        crate::state::provisioning::medialive_resources::MEDIALIVE_CLUSTER => {
            &["ClusterType", "InstanceRoleArn"]
        }
        // A CHANNEL PLACEMENT GROUP keeps the cluster it was created in: that cluster is the
        // `@httpLabel` of every call on the group, so a declaration naming another cluster
        // describes a group in that cluster rather than this one.
        crate::state::provisioning::medialive_resources::MEDIALIVE_CHANNEL_PLACEMENT_GROUP => {
            &["ClusterId"]
        }
        // An INPUT keeps what it was made as: the kind of input it is, the VPC it answers in and
        // whether it is reached on premises are members of `CreateInput` and of no member of
        // `UpdateInput` — which takes an input's destinations, devices, security groups, flows,
        // name, role, sources and transport settings and none of those three
        // (`smithy_query(query="operation",operation="CreateInput,UpdateInput")`) — so a
        // declaration restating one of them asks for a DIFFERENT input.
        crate::state::provisioning::medialive_resources::MEDIALIVE_INPUT => {
            &["InputNetworkLocation", "Type", "Vpc"]
        }
        // A CHANNEL keeps the class it was made in and the VPC it egresses through: `channelClass`
        // and `vpc` are members of `CreateChannel` and of no member of `UpdateChannel` — the class
        // is changed by that service's own `UpdateChannelClass`, and a channel's VPC placement is
        // not changed at all (`smithy_query(query="operation",operation="CreateChannel,\
        // UpdateChannel")`) — so a declaration restating one of them asks for a DIFFERENT channel.
        crate::state::provisioning::medialive_resources::MEDIALIVE_CHANNEL => {
            &["ChannelClass", "Vpc"]
        }
        // An Amazon EFS FILE SYSTEM keeps what it was made with: the zone a One Zone file
        // system lives in, whether it is encrypted and under which key, and its performance
        // mode are members of `CreateFileSystem` and of no member of `UpdateFileSystem` —
        // which takes a file system's id with a throughput mode and a provisioned amount and
        // nothing else — so a declaration restating one of them asks for a DIFFERENT file
        // system, which CloudFormation replaces.
        EFS_FILE_SYSTEM => &[
            "AvailabilityZoneName",
            "Encrypted",
            "KmsKeyId",
            "PerformanceMode",
        ],
        // An ACCESS POINT keeps everything it was created with: Amazon EFS publishes no call
        // that edits one — `CreateAccessPoint` takes the file system, the POSIX user, the root
        // directory and the client token, and the only call that changes an access point
        // afterwards is a tagging call — so a declaration restating any of them asks for a
        // DIFFERENT access point.
        EFS_ACCESS_POINT => &["ClientToken", "FileSystemId", "PosixUser", "RootDirectory"],
        // A MOUNT TARGET is placed where its create placed it: the file system it serves, the
        // subnet it is in and the address it answers at are members of `CreateMountTarget` and
        // of no call that changes one — `ModifyMountTargetSecurityGroups` takes the security
        // groups and nothing else — so a declaration restating one of them asks for a
        // DIFFERENT mount target.
        EFS_MOUNT_TARGET => &["FileSystemId", "IpAddress", "SubnetId"],
        // An S3 Files FILE SYSTEM keeps everything it was made with: the bucket it is scoped
        // to, the prefix inside that bucket, the key it is encrypted under and the role it
        // reaches S3 through are members of `CreateFileSystem` and of no call that changes a
        // file system — that service publishes no update of one at all
        // (`smithy_query(query="digest")` on that model) — so a declaration restating one of
        // them asks for a DIFFERENT file system, which CloudFormation replaces.
        s3files_resources::S3FILES_FILE_SYSTEM => &["Bucket", "KmsKeyId", "Prefix", "RoleArn"],
        // An ACCESS POINT keeps everything it was created with too: `CreateAccessPoint` takes
        // the file system, the POSIX user and the root directory, and the only call that
        // changes an access point afterwards is a tagging call.
        s3files_resources::S3FILES_ACCESS_POINT => {
            &["FileSystemId", "PosixUser", "RootDirectory"]
        }
        // A MOUNT TARGET is placed where its create placed it: the file system it serves, the
        // subnet it is in, the addresses it answers at and the address family it answers over
        // are members of `CreateMountTarget` and of no call that changes one —
        // `UpdateMountTarget` takes the security groups and nothing else — so a declaration
        // restating one of them asks for a DIFFERENT mount target.
        s3files_resources::S3FILES_MOUNT_TARGET => {
            &["FileSystemId", "IpAddressType", "Ipv4Address", "Ipv6Address", "SubnetId"]
        }
        // A FILE SYSTEM POLICY is the document ON one file system, and the file system is its
        // whole identity: a declaration naming another file system is a policy on a different
        // resource, while the DOCUMENT itself is what `PutFileSystemPolicy` "creates or
        // replaces" in place.
        s3files_resources::S3FILES_FILE_SYSTEM_POLICY => &["FileSystemId"],
        // An Amazon S3 ACCESS POINT keeps everything `CreateAccessPoint` fixed: the BUCKET it
        // fronts, the account that bucket lives under, the VPC configuration that confines it
        // and the Block Public Access settings it was created with are members of that create
        // and of no call that changes a point afterwards — Amazon S3 Control publishes no update
        // of an access point at all, its only calls on one being the policy puts, the scope puts
        // and the tagging calls (`smithy_query(query="digest")` on that model) — so a
        // declaration restating one of them asks for a DIFFERENT access point, which
        // CloudFormation replaces. Its TAG SET is not among them: `TagResource` and
        // `UntagResource` address the point's own ARN, so the set one carries is changed in
        // place ([`crate::state::provisioning::s3_access_point::retag`]).
        crate::state::provisioning::s3_access_point::S3_ACCESS_POINT => &[
            "Bucket",
            "BucketAccountId",
            "PublicAccessBlockConfiguration",
            "VpcConfiguration",
        ],
        // An Amazon S3 BUCKET keeps the NAMESPACE it was created in: `BucketNamespace` is what
        // `CreateBucket` takes as the namespace the bucket's name is allocated from
        // (`smithy_query(query="shape", shape="BucketNamespace")` of the `s3` model), and Amazon
        // S3 publishes no call that moves a bucket from one namespace to the other — a bucket's
        // name is allocated once, when the bucket is made — so a declaration restating it asks
        // for a DIFFERENT bucket, which CloudFormation replaces.
        crate::state::template::S3_BUCKET => &["BucketNamespace"],
        // An Amazon S3 BUCKET POLICY is the same case: the policy IS the document on one bucket
        // — `PutBucketPolicy` "applies an Amazon S3 bucket policy to an Amazon S3 bucket",
        // `GetBucketPolicy` reads it and `DeleteBucketPolicy` removes it, each addressing it by
        // that bucket alone, and Amazon S3 publishes no call that moves a policy to another
        // bucket — so a declaration naming another bucket asks for a DIFFERENT policy, which
        // CloudFormation replaces, while the `PolicyDocument` itself is what that put replaces in
        // place. The type declares no name of its own, so [`name_is_create_only`] has nothing to
        // catch here and the replacement's identity is the fresh generated name the rename pass
        // gives it ([`crate::state::replacing_update`]).
        crate::state::provisioner::S3_BUCKET_POLICY => {
            &[crate::state::provisioner::S3_BUCKET_POLICY_BUCKET_PROPERTY]
        }
        // A session is encrypted under the key it was created with: `encryptionKeyArn` is a
        // member of `CreateSession` and of no member of `UpdateSession` (which takes a
        // session's identifier and its metadata alone), so a declaration naming another key
        // asks for a different session.
        BEDROCK_SESSION => &["EncryptionKeyArn"],
        // A prompt VERSION and a flow VERSION are each a SNAPSHOT of the resource they were cut
        // from: Amazon Bedrock Agent publishes no update of either — `CreatePromptVersion` and
        // `CreateFlowVersion` take the resource to cut from and a description of the cut, and the
        // only calls on a version afterwards are its read and its delete — so a declaration
        // restating either asks for a DIFFERENT version, which CloudFormation replaces.
        BEDROCK_PROMPT_VERSION => &[BEDROCK_PROMPT_ARN_PROPERTY, "Description"],
        BEDROCK_FLOW_VERSION => &[BEDROCK_FLOW_ARN_PROPERTY, "Description"],
        // A cut guardrail REVISION is the same case: Amazon Bedrock publishes no update of one
        // — `CreateGuardrailVersion` takes the guardrail to cut from and a description of the
        // cut, and the only calls on a revision afterwards are its read and its delete — so a
        // declaration restating either asks for a DIFFERENT revision, which CloudFormation
        // replaces.
        BEDROCK_GUARDRAIL_VERSION => &[BEDROCK_GUARDRAIL_IDENTIFIER_PROPERTY, "Description"],
        // So is a cut AUTOMATED REASONING POLICY VERSION: that service publishes no update of
        // one, `CreateAutomatedReasoningPolicyVersion` taking the policy to cut from and the
        // definition hash the cut is pinned at, so a declaration restating either asks for a
        // different version.
        BEDROCK_AUTOMATED_REASONING_POLICY_VERSION => {
            &[BEDROCK_LAST_UPDATED_HASH_PROPERTY, BEDROCK_POLICY_ARN_PROPERTY]
        }
        // A prompt ROUTER keeps everything its create made it with: Amazon Bedrock publishes no
        // update of one at all — `CreatePromptRouter` takes the router's name, description,
        // target models, routing criteria and fallback model, and the only calls on a router
        // afterwards are its read, its delete and the tagging calls — so a declaration
        // restating any of them asks for a DIFFERENT router, which CloudFormation replaces.
        // (Its NAME is one of them, which is why it is listed here rather than left to the name
        // convention.)
        BEDROCK_INTELLIGENT_PROMPT_ROUTER => &[
            "Description",
            "FallbackModel",
            "Models",
            BEDROCK_PROMPT_ROUTER_NAME_PROPERTY,
            "RoutingCriteria",
        ],
        // An Amazon Bedrock RETRIEVAL INSTRUCTION keeps the customer managed key its content is
        // encrypted at rest with: `UpdateRetrievalInstruction` takes the instruction's id, its
        // new content and its description and nothing else, so a declaration restating the key
        // asks for an instruction this stack can only make by creating it. (Its NAME is in that
        // position too, and is read from the declaration by the name convention —
        // [`name_is_create_only`] — rather than catalogued here.)
        BEDROCK_RETRIEVAL_INSTRUCTION => &[BEDROCK_RETRIEVAL_INSTRUCTION_KEY_PROPERTY],
        // A RESOURCE POLICY is the document ON one resource, and that resource is its whole
        // identity: a declaration naming another resource is a policy on a different resource,
        // while the DOCUMENT itself is what `PutResourcePolicy` replaces in place.
        BEDROCK_RESOURCE_POLICY => &[BEDROCK_RESOURCE_ARN_PROPERTY],
        // An Amazon Lex V2 resource policy is in exactly that position: the bot or the alias
        // the document is attached to IS the policy's identity — every call of that service on
        // one addresses it by that resource's ARN — so a declaration naming another resource is
        // a policy on a different resource, while the DOCUMENT itself is what
        // `UpdateResourcePolicy` replaces in place.
        crate::state::provisioner::lex_bots::LEX_RESOURCE_POLICY => {
            &[crate::state::provisioner::lex_bots::RESOURCE_ARN_PROPERTY]
        }
        // A flow ALIAS is an alias OF one flow: `UpdateFlowAlias` takes the flow and the alias
        // together with the alias's new name, description, routing and concurrency, and no call
        // moves an alias between flows — so a declaration naming another flow asks for a
        // different alias, while every other property of the type reaches the alias in place.
        // (Its `Tags` are the tagging calls', which that update does not carry, so a changed
        // `Tags` map is reported as a change the deployment could not apply.)
        BEDROCK_FLOW_ALIAS => &[BEDROCK_FLOW_ARN_PROPERTY],
        // An application inference profile keeps everything its create made it with: Amazon
        // Bedrock publishes no update of one at all — `CreateInferenceProfile` takes the
        // profile's name, its description and the model source it copies from, and the only
        // calls on a profile afterwards are its read, its delete and the tagging calls — so a
        // declaration restating any of them asks for a DIFFERENT profile, which CloudFormation
        // replaces. (Its NAME is one of them, which is why it is listed here rather than left
        // to the name convention.)
        BEDROCK_APPLICATION_INFERENCE_PROFILE => {
            &["Description", "InferenceProfileName", "ModelSource"]
        }
        // A trigger keeps the TYPE it fires on, the WORKFLOW it belongs to and whether its
        // create started it: all three are members of `CreateTrigger` and of no member of
        // `TriggerUpdate` — which takes a trigger's description, schedule, actions, predicate
        // and event batching condition and nothing else
        // (`smithy_query(query="shape",shape="TriggerUpdate")`) — so a declaration restating
        // one of them asks for a DIFFERENT trigger, which CloudFormation replaces. (Its NAME
        // is in that position through [`name_is_create_only`], and every other property of the
        // type is a member of that update.)
        crate::state::provisioner::glue_triggers::GLUE_TRIGGER => {
            crate::state::provisioner::glue_triggers::GLUE_TRIGGER_CREATE_ONLY_PROPERTIES
        }
        // A spending limit is a cost control ABOUT one device: `UpdateSpendingLimit` takes
        // the limit's amount and its period and no device at all, so a declaration naming
        // another device asks for a different limit.
        BRAKET_SPENDING_LIMIT => &["DeviceArn"],
        // A support permit keeps everything its create recorded: AWS Support Authorization
        // publishes no update of a permit at all — `CreateSupportPermit` records the
        // authorization and `DeleteSupportPermit` revokes it — so a declaration restating the
        // authorized actions and resources, the description, the signing key or the support case
        // it was raised for asks for a DIFFERENT permit, which CloudFormation replaces. (Its
        // NAME is in that position through [`name_is_create_only`], and its `Tags` are
        // reconciled through that service's own `TagResource`/`UntagResource`.)
        SUPPORTAUTHZ_SUPPORT_PERMIT => &[
            "Description",
            "Permit",
            "SigningKeyInfo",
            "SupportCaseDisplayId",
        ],
        // A vocabulary FILTER keeps the language its words are in: `UpdateVocabularyFilter`
        // takes the filter's own name together with the words it is rebuilt from and takes no
        // `LanguageCode` at all, so a declaration naming another language asks for a DIFFERENT
        // filter. (Its NAME is in that position through [`name_is_create_only`], and every
        // other property of the type is a member of that update. The two VOCABULARY types and
        // the Call Analytics CATEGORY have no property in this position: each of their updates
        // takes every property of its type but the name.)
        crate::state::provisioner::transcribe_resources::TRANSCRIBE_VOCABULARY_FILTER => {
            &["LanguageCode"]
        }
        // A trained DOCUMENT CLASSIFIER keeps everything its training was fitted from: Amazon
        // Comprehend publishes no update of a classifier at all — the calls on one after its
        // create are its read, its delete, the resource-policy calls and the tagging calls — so a
        // declaration restating the data it was trained from, the role that read it, the language
        // or the mode asks for a DIFFERENT classifier, which CloudFormation replaces. (Its own
        // name and its `VersionName` are in that position through [`name_is_create_only`] and the
        // identity those two build, and its `Tags` are reconciled through that service's own
        // tagging calls.)
        crate::state::provisioner::comprehend_document_classifier::COMPREHEND_DOCUMENT_CLASSIFIER => {
            crate::state::provisioner::comprehend_document_classifier::DOCUMENT_CLASSIFIER_REPLACEMENT_PROPERTIES
        }
        // An Amazon Managed Service for Prometheus WORKSPACE keeps the customer managed key its
        // data is encrypted with: `CreateWorkspace` takes the `kmsKeyArn` and no call of that
        // service re-keys a workspace that exists, so a declaration naming another key asks for
        // a DIFFERENT workspace. Its `Alias`, its alert manager definition, its logging
        // configurations and its workspace configuration are each applied in place
        // ([`crate::state::provisioner::aps_resources`]).
        APS_WORKSPACE => &["KmsKeyArn"],
        // An ANOMALY DETECTOR keeps the workspace it evaluates inside and the ALIAS it is known
        // by: `PutAnomalyDetector` takes the detector's interval, its missing-data action, its
        // configuration and its labels, addressed by the workspace and the detector's own id,
        // and takes no alias at all — so a declaration restating either asks for a different
        // detector.
        APS_ANOMALY_DETECTOR => &[
            crate::state::provisioner::aps_resources::APS_ALIAS_PROPERTY,
            crate::state::provisioner::aps_resources::APS_WORKSPACE_PROPERTY,
        ],
        // A RULE GROUPS NAMESPACE keeps the workspace it lives in: `PutRuleGroupsNamespace` takes
        // the namespace's `data` under the workspace and the name that address it, so a
        // declaration naming another workspace asks for a different namespace. (Its `Name` is in
        // that same position through [`name_is_create_only`], that call addressing one by it.)
        APS_RULE_GROUPS_NAMESPACE => {
            &[crate::state::provisioner::aps_resources::APS_WORKSPACE_PROPERTY]
        }
        // An Amazon IVS real-time ENCODER CONFIGURATION keeps the video settings its create
        // fixed: that service publishes no update of one at all — `CreateEncoderConfiguration`
        // takes the name and the `video` settings, and the only calls on a configuration
        // afterwards are its read, its delete and the tagging calls — so a declaration
        // restating the settings asks for a DIFFERENT configuration, which CloudFormation
        // replaces. (Its `Name` is in that same position through [`name_is_create_only`].)
        IVS_ENCODER_CONFIGURATION => &["Video"],
        // A PUBLIC KEY keeps the material it was imported with, for the same reason: that
        // service publishes no update of one, so a declaration restating the material asks
        // for a different key.
        IVS_PUBLIC_KEY => &["PublicKeyMaterial"],
        // A STORAGE CONFIGURATION keeps the Amazon S3 destination its create fixed, for the
        // same reason: that service publishes no update of one, and the bucket IS the
        // destination recordings are written to.
        IVS_STORAGE_CONFIGURATION => &["S3"],
        // An INGEST CONFIGURATION keeps everything but the STAGE it is attached to:
        // `UpdateIngestConfiguration` takes that configuration's `arn` with a new `stageArn`
        // and nothing else ("only the stage ARN attached to the IngestConfiguration can be
        // updated"), so a declaration restating its protocol, its ingest security or the user
        // it identifies asks for a DIFFERENT configuration. (Its `Name` is in that same
        // position through [`name_is_create_only`], that call taking no name either.)
        IVS_INGEST_CONFIGURATION => &["IngestProtocol", "InsecureIngest", "UserId"],
        // An Amazon IVS low-latency STREAM KEY keeps the channel it was made for: that
        // service publishes no update of a stream key at all — `CreateStreamKey` takes the
        // `channelArn` it belongs to, and the only calls on a key afterwards are its reads,
        // its delete and the tagging calls — so a declaration naming another channel asks for
        // a DIFFERENT key, which CloudFormation replaces.
        IVS_STREAM_KEY => &["ChannelArn"],
        // A PLAYBACK KEY PAIR keeps the material it was imported with, for the same reason:
        // that service publishes no update of one, so a declaration restating the material
        // asks for a different key pair. (Its `Name` is in that same position through
        // [`name_is_create_only`].)
        IVS_PLAYBACK_KEY_PAIR => &["PublicKeyMaterial"],
        // A RECORDING CONFIGURATION keeps everything its create fixed, for the same reason:
        // that service publishes no update of one, and the destination IS where a channel's
        // recordings are written.
        IVS_RECORDING_CONFIGURATION => &[
            "DestinationConfiguration",
            "RecordingReconnectWindowSeconds",
            "RenditionConfiguration",
            "ThumbnailConfiguration",
        ],
        // A CHANNEL and a PLAYBACK RESTRICTION POLICY have no create-only property at all:
        // `UpdateChannel` takes a channel's `arn` with every member its create took bar the
        // tags, and `UpdatePlaybackRestrictionPolicy` takes a policy's `arn` with its
        // allow-lists, its strict-origin flag and a new name — so a declaration restating any
        // of those is applied to the resource the stack has.
        // A MediaPackage v2 CHANNEL keeps what its create fixed: its `InputType` is "an
        // immutable field" and its `OutputLockingMode` "is immutable after channel creation",
        // and neither is a member of `UpdateChannel` — which takes a channel's description, its
        // input-switch and output-header configurations and its multiview configuration
        // (`smithy_query(query="operation",operation="CreateChannel,UpdateChannel")`) — so a
        // declaration restating either asks for a DIFFERENT channel, which CloudFormation
        // replaces. Its own name, and the GROUP it lives in, are in that position through
        // [`name_is_create_only`] and [`composite_identity_properties`]'s reading of a child's
        // address: every call on the channel binds the group beside the name.
        MEDIAPACKAGEV2_CHANNEL => &[
            mediapackagev2::CHANNEL_GROUP_NAME_PROPERTY,
            "InputType",
            "OutputLockingMode",
        ],
        // An ORIGIN ENDPOINT keeps the channel it is attached to, for that same reason: every
        // call on the endpoint binds the group and the channel beside the endpoint's name, so a
        // declaration naming another parent asks for a different endpoint. Every other property
        // of the type is a member of `UpdateOriginEndpoint`, which takes the whole packaging
        // configuration.
        MEDIAPACKAGEV2_ORIGIN_ENDPOINT => mediapackagev2::CHANNEL_ADDRESS,
        // Either POLICY type keeps the resource it is the policy OF: that is its whole
        // identity, so a declaration re-pointing any part of it names a DIFFERENT policy
        // ([`composite_identity_properties`]). The document itself is re-put in place.
        MEDIAPACKAGEV2_CHANNEL_POLICY => mediapackagev2::CHANNEL_ADDRESS,
        MEDIAPACKAGEV2_ORIGIN_ENDPOINT_POLICY => mediapackagev2::ORIGIN_ENDPOINT_ADDRESS,
        // An investigation group keeps the RETENTION its create fixed: `retentionInDays` is a
        // member of `CreateInvestigationGroup` and of no member of `UpdateInvestigationGroup`
        // — which takes the group's role, encryption configuration, tag key boundaries, chat
        // channels, CloudTrail flag and cross-account configurations and nothing else
        // (`smithy_query(query="operation",operation="UpdateInvestigationGroup")`) — so a
        // declaration restating it asks for a DIFFERENT group. (Its `Name` is in that same
        // position through [`name_is_create_only`], that call taking no name either.)
        AIOPS_INVESTIGATION_GROUP => &["RetentionInDays"],
        // An Agent Registry REGISTRY keeps the key its content is encrypted with:
        // `encryptionConfiguration` is a member of `CreateRegistry` and of no member of
        // `UpdateRegistry` — which takes the registry's name, description, discovery, approval,
        // schema, auto-detection and record-visibility configuration and nothing else
        // (`smithy_query(query="operation",operation="UpdateRegistry")`) — so a declaration
        // restating it asks for a DIFFERENT registry.
        crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY => {
            &["EncryptionConfiguration"]
        }
        // A RECORD keeps the REGISTRY it lives in: every call on a record binds the registry
        // beside the record's own id, so a declaration naming another registry asks for a
        // different record. Every other property of the type is a member of
        // `UpdateRegistryRecord`, which takes the record's name, display name, description,
        // type, descriptors, skill package, version, custom metadata and provenance.
        crate::state::provisioner::agent_registry_resources::AGENT_REGISTRY_REGISTRY_RECORD => {
            &["RegistryId"]
        }
        // A DevOps Agent AGENT SPACE keeps the key its content is encrypted with: `kmsKeyArn` is
        // a member of `CreateAgentSpace` and of no member of `UpdateAgentSpace` — which takes the
        // space's name, description, locale, preferences and source mode and nothing else
        // (`smithy_query(query="operation",operation="UpdateAgentSpace")`) — so a declaration
        // restating it asks for a DIFFERENT space.
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_AGENT_SPACE => {
            &["KmsKeyArn"]
        }
        // A PRIVATE CONNECTION keeps the whole MODE it was created in: `mode` is a member of
        // `CreatePrivateConnection` and of no call that changes one — that service's only update
        // of a connection replaces its certificate
        // (`smithy_query(query="operation",operation="UpdatePrivateConnectionCertificate")`) —
        // so a declaration restating the configuration asks for a different connection.
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_PRIVATE_CONNECTION => {
            &["ConnectionConfiguration"]
        }
        // An ASSOCIATION keeps the SPACE it is in: every call on one binds the space beside the
        // association's own id, so a declaration naming another space asks for a different
        // association. Every other property of the type is a member of `UpdateAssociation`,
        // which takes the association's configuration, capabilities and notification policy.
        crate::state::provisioner::devops_agent_resources::DEVOPSAGENT_ASSOCIATION => {
            &["AgentSpaceId"]
        }
        // A custom game build keeps what its create made it with: the operating system its
        // binaries run on, the server SDK version they were integrated with and the Amazon S3
        // location the files were read from are members of `CreateBuild` and of no member of
        // `UpdateBuild` — which takes a build's id with a new name and version and nothing
        // else — so a declaration restating one of them asks for a DIFFERENT build, which
        // CloudFormation replaces.
        GAMELIFT_BUILD => &["OperatingSystem", "ServerSdkVersion", "StorageLocation"],
        // A Realtime script keeps the runtime it was created on: `NodeJsVersion`'s own doc is
        // "This value cannot be updated later", and `UpdateScript` takes a script's id with a
        // new name, version and content source — so a declaration restating the runtime asks
        // for a different script. (Its `Name` is renamable in place through
        // [`name_is_create_only`], as a build's is.)
        GAMELIFT_SCRIPT => &["NodeJsVersion"],
        // An Amazon GameLift Servers ALIAS keeps nothing: `UpdateAlias` takes the `AliasId`
        // that service minted with a new name, description and routing strategy, which is
        // every property the type declares, so no change to one replaces it.
        GAMELIFT_ALIAS => &[],
        // A custom LOCATION is its NAME: `CreateLocation` takes that name and nothing else but
        // tags, and that service publishes no update of a location — so the only change that
        // can be asked for is a rename, which [`name_is_create_only`] already replaces.
        GAMELIFT_LOCATION => &[],
        // A hosting FLEET keeps what its create made it with: `UpdateFleetAttributes` takes a
        // fleet's id with a new name, description, protection policy, creation-limit policy,
        // metric groups and Anywhere configuration
        // (`smithy_query(query="operation",operation="UpdateFleetAttributes")`), so every
        // OTHER property of the type is one `CreateFleet` alone takes and a declaration
        // restating it asks for a DIFFERENT fleet.
        GAMELIFT_FLEET => &[
            "BuildId",
            "CertificateConfiguration",
            "ComputeType",
            "EC2InboundPermissions",
            "EC2InstanceType",
            "FleetType",
            "InstanceRoleARN",
            "InstanceRoleCredentialsProvider",
            "Locations",
            "LogPaths",
            "PeerVpcAwsAccountId",
            "PeerVpcId",
            "RuntimeConfiguration",
            "ScriptId",
            "ServerLaunchParameters",
            "ServerLaunchPath",
        ],
        // A game session QUEUE and a matchmaking CONFIGURATION each keep only their NAME:
        // `UpdateGameSessionQueue` and `UpdateMatchmakingConfiguration` each take that name as
        // the handle they address the resource by and every other property of the type as the
        // new configuration, so only a rename replaces either ([`name_is_create_only`]).
        GAMELIFT_GAME_SESSION_QUEUE | GAMELIFT_MATCHMAKING_CONFIGURATION => &[],
        // A matchmaking RULE SET keeps its BODY: that service publishes no update of a rule
        // set at all — a rule set is created, read and deleted — so a declaration restating
        // the body asks for a DIFFERENT rule set, which CloudFormation replaces.
        GAMELIFT_MATCHMAKING_RULE_SET => &["RuleSetBody"],
        // Amazon VPC Lattice publishes an update for a resource gateway's SECURITY GROUPS
        // (`UpdateResourceGateway` takes `securityGroupIds` and nothing else) and for a
        // configuration's port ranges and allowed sharing (`UpdateResourceConfiguration`), so
        // every OTHER property of either type is one its create alone takes: a declaration
        // restating one asks for a different resource, which CloudFormation replaces. An
        // ASSOCIATION is the binding between two resources, so every side of it is
        // create-only; the VPC association's security groups are `UpdateServiceNetworkVpc\
        // Association`'s own member and so reach it in place. (Each type's `Name`, where it
        // has one, is in that position through [`name_is_create_only`].)
        VPCLATTICE_RESOURCE_GATEWAY => &["IpAddressType", "SubnetIds", "VpcIdentifier"],
        VPCLATTICE_RESOURCE_CONFIGURATION => &[
            "ResourceConfigurationDefinition",
            "ResourceConfigurationGroupId",
            "ResourceConfigurationType",
            "ResourceGatewayId",
        ],
        VPCLATTICE_SERVICE_NETWORK_RESOURCE_ASSOCIATION => {
            &["ResourceConfigurationId", "ServiceNetworkId"]
        }
        VPCLATTICE_SERVICE_NETWORK_VPC_ASSOCIATION => {
            &["ServiceNetworkIdentifier", "VpcIdentifier"]
        }
        // An AWS HealthLake FHIR data store keeps what its create made it with: the FHIR
        // release version it hosts, the Synthea data it was preloaded with and the key it is
        // encrypted under are members of `CreateFHIRDatastore` and of no member of
        // `UpdateFHIRDatastore` — which takes a store's id with its name and its analytics,
        // NLP, profile, identity-provider and backup configurations and nothing else
        // (`smithy_query(query="operation",operation="CreateFHIRDatastore,\
        // UpdateFHIRDatastore")`) — so a declaration restating one of them asks for a
        // DIFFERENT data store, which CloudFormation replaces.
        HEALTHLAKE_FHIR_DATASTORE => &[
            "DatastoreTypeVersion",
            "PreloadDataConfig",
            "SseConfiguration",
        ],
        // A data transformation profile keeps what it was created with too: its name, the
        // source format it converts from, the source its DRAFT content came from and the key
        // that content is encrypted at rest under are members of
        // `CreateDataTransformationProfile` and of no member of
        // `UpdateDataTransformationProfile`, which takes a profile's id with a new mapping and
        // a change description alone — so a declaration restating any of them asks for a
        // DIFFERENT profile.
        HEALTHLAKE_DATA_TRANSFORMATION_PROFILE => {
            &["KmsKeyId", "ProfileName", "Source", "SourceFormat"]
        }
        // An AWS HealthImaging data store keeps EVERYTHING its create made it with: its name
        // and the key its content is encrypted under are members of `CreateDatastore`, and
        // that service publishes no call that changes a data store at all — its operations on
        // one are `GetDatastore`, `ListDatastores`, `DeleteDatastore` and the tagging calls
        // alone (`smithy_query(query="list_operations")` on the medical-imaging model lists no
        // `UpdateDatastore`) — so a declaration restating either asks for a DIFFERENT data
        // store, which CloudFormation replaces.
        crate::state::provisioner::health_imaging_datastores::HEALTH_IMAGING_DATASTORE => {
            &["DatastoreName", "KmsKeyArn"]
        }
        // An Amazon SageMaker AI MODEL keeps everything `CreateModel` made it with: that
        // service publishes no call that changes a model — its operations on one are
        // `DescribeModel`, `DeleteModel` and the tagging calls alone
        // (`smithy_query(query="list_operations")` on SageMaker's model lists no `UpdateModel`)
        // — so a declaration restating any of its properties asks for a DIFFERENT model, which
        // CloudFormation replaces: it creates the model the new declaration asks for, publishes
        // that name through `Ref` and the stack's outputs, and deletes the one it superseded.
        // Re-pointing a model at a newly trained artifact (`PrimaryContainer.ModelDataUrl`) is
        // that update. (Its `ModelName` is in this position through [`name_is_create_only`],
        // and its `Tags` are deliberately absent: SageMaker changes a resource's tags in place
        // through its own `AddTags`/`DeleteTags`.)
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_MODEL => &[
            "Containers",
            "EnableNetworkIsolation",
            "ExecutionRoleArn",
            "InferenceExecutionConfig",
            "PrimaryContainer",
            "VpcConfig",
        ],
        // An ENDPOINT CONFIGURATION is in exactly that position: `CreateEndpointConfig`
        // registers the variants and the settings an endpoint is then deployed from, and
        // SageMaker publishes no call that edits a configuration that exists (the same listing
        // shows no `UpdateEndpointConfig`) — an endpoint is moved to ANOTHER configuration
        // instead. So a declaration restating any of these asks for a different configuration,
        // which CloudFormation replaces, under the same two exceptions as the model's.
        //
        // The model registry's GROUP (`AWS::SageMaker::ModelPackageGroup`) is the one SageMaker
        // type these arms create that this rule covers and this catalogue deliberately leaves
        // out: that service publishes no call that changes a group either, but the pass that
        // gives a replacement a physical name of its own
        // ([`crate::state::replacing_update::rename_replacements`]) does not rename this type,
        // so the deployment would have nothing to create the replacement under and the update
        // would report a different refusal rather than being carried out. A row here without
        // that half would change which refusal a client reads and nothing else.
        crate::state::provisioner::sagemaker_resources::SAGEMAKER_ENDPOINT_CONFIG => &[
            "AsyncInferenceConfig",
            "DataCaptureConfig",
            "EnableNetworkIsolation",
            "ExecutionRoleArn",
            "ExplainerConfig",
            "KmsKeyId",
            "ProductionVariants",
            "ShadowProductionVariants",
            "VpcConfig",
        ],
        // A VPC Lattice service network keeps the SHARING setting it was created with:
        // `UpdateServiceNetwork` takes the network's `authType` and nothing else, so a
        // declaration restating the sharing configuration asks for a different network. (Its
        // `Name` is in that position through [`name_is_create_only`], and its `Tags` reach the
        // network through that service's own `TagResource`/`UntagResource`.)
        VPCLATTICE_SERVICE_NETWORK => &["SharingConfig"],
        // An access log subscription keeps the resource it MONITORS and the log type it
        // monitors it for: `UpdateAccessLogSubscription` takes the destination and nothing
        // else, so a declaration restating either asks for a different subscription.
        VPCLATTICE_ACCESS_LOG_SUBSCRIPTION => &["ResourceIdentifier", "ServiceNetworkLogType"],
        // A Quick Setup configuration manager keeps the DEFINITIONS it was created with:
        // `UpdateConfigurationDefinition` addresses ONE definition by the `Id` Quick Setup
        // minted for it — a value no template states — and takes neither the definition's
        // `Type` nor the list itself, so that service publishes no call that adds a
        // definition, removes one or re-types one. A declaration restating the list therefore
        // asks for a DIFFERENT manager, which CloudFormation replaces. (Its `Name` and
        // `Description` are `UpdateConfigurationManager`'s own members, so a change to either
        // reaches the manager in place — the `Name` through [`name_is_create_only`], which
        // excludes this type — and its `Tags` reach it through that service's own
        // `TagResource`/`UntagResource`.)
        SSM_QUICKSETUP_CONFIGURATION_MANAGER => &["ConfigurationDefinitions"],
        // A Direct Connect gateway keeps the Amazon-side ASN it was created with:
        // `amazonSideAsn` is a member of `CreateDirectConnectGateway` and of no member of
        // `UpdateDirectConnectGateway`, which "updates the NAME of a current Direct Connect
        // gateway" and takes nothing else — so a declaration naming another ASN asks for a
        // different gateway, which CloudFormation replaces.
        //
        // Its `Tags` are here for the reason a training dataset's are rather than as an
        // exception: that service does change a gateway's tags in place, through its own
        // `TagResource`/`UntagResource`, but no arm of [`crate::state::provisioner`] calls them
        // for this type yet — so a changed tag set is applied by replacing the gateway, whose
        // create carries the tags, rather than reported as applied by nothing. A tag arm
        // retires this entry.
        DIRECT_CONNECT_GATEWAY => &["AmazonSideAsn", "Tags"],
        // A resiliency group keeps the resiliency model it was created to meet:
        // `intendedResiliencyModel` is a member of `CreateResiliencyGroup` and of no member of
        // `UpdateResiliencyGroup`, which takes the group's id and a new name alone — so a
        // declaration naming another model asks for a different group. Its `Tags` are here for
        // the same reason the gateway's are.
        DIRECT_CONNECT_RESILIENCY_GROUP => &["IntendedResiliencyModel", "Tags"],
        // Everything about a Directory Service directory but its single sign-on flag is fixed
        // when that service makes it: the fully qualified name, the NetBIOS short name, the
        // administrator password, the placement and the edition or size are all members of
        // `CreateMicrosoftAD`/`CreateDirectory`, and that service publishes no call that
        // changes any of them on a directory that exists — so a declaration restating one asks
        // for a DIFFERENT directory, which CloudFormation replaces. `CreateAlias` is here for
        // the same reason: an alias "cannot be deleted or reused", so asking for one on a
        // directory that already carries its own is asking for another directory. (The `Name`
        // is in this position through [`name_is_create_only`] as well. `EnableSso` is
        // deliberately absent: `EnableSso`/`DisableSso` turn the flag over in place, which is
        // what [`crate::state::provisioner`] applies for a changed declaration of it.)
        DIRECTORY_SERVICE_MICROSOFT_AD => &[
            "CreateAlias",
            "Edition",
            "Password",
            "ShortName",
            "VpcSettings",
        ],
        DIRECTORY_SERVICE_SIMPLE_AD => &[
            "CreateAlias",
            "Description",
            "Password",
            "ShortName",
            "Size",
            "VpcSettings",
        ],
        // An Application Signals instrumentation configuration keeps everything it was created
        // with: "configurations are immutable after creation"
        // (`CreateInstrumentationConfiguration`), and that service publishes no call that
        // changes one at all — so a declaration restating any property asks for a DIFFERENT
        // configuration, which CloudFormation replaces. Its own four identity dimensions (the
        // service, the environment, the signal type and the location) are among them for the
        // same reason every other property is: the record the create wrote is the whole of the
        // resource. (A GROUPING CONFIGURATION needs no entry: `PutGroupingConfiguration` is
        // documented "Creates or updates the grouping configuration for this account", so a
        // changed declaration reaches the configuration in place. An SLO needs none either:
        // every property of it beside its name is a member of `UpdateServiceLevelObjective`.)
        APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG => &[
            "AttributeFilters",
            "CaptureConfiguration",
            "Description",
            "Environment",
            "ExpiresAt",
            "InstrumentationType",
            "Location",
            "Service",
            "SignalType",
            "Tags",
        ],
        // Clean Rooms ML publishes no call that changes a training dataset at all: the
        // dataset's description, the role it reads its data with and the datasets themselves
        // are all fixed when `CreateTrainingDataset` records it, so a declaration restating one
        // of them asks for a different dataset. (Its NAME is in the same position through
        // [`name_is_create_only`].) Its `Tags` are here for the same reason rather than as an
        // exception: that service does change a dataset's tags in place, through its own
        // `TagResource`/`UntagResource`, but no arm of [`crate::state::provisioner`] calls
        // them for this type yet — so a changed tag set is applied by replacing the dataset,
        // whose create carries the tags, rather than reported as applied by nothing. A tag arm
        // retires this entry.
        CLEANROOMSML_TRAINING_DATASET => &["Description", "RoleArn", "Tags", "TrainingData"],
        // No arm of [`crate::state::provisioner`] calls an update for any of the four Clean
        // Rooms / Clean Rooms ML estate types yet, so every property either service CAN change
        // in place is here rather than reported as applied by nothing: a changed declaration
        // asks for a resource configured that way, which CloudFormation gets by replacing the
        // one it has. (Each type's own name is in the same position through
        // [`name_is_create_only`], and the parts of an identity — a membership's
        // `CollaborationIdentifier`, an association's `MembershipIdentifier` and
        // `ConfiguredModelAlgorithmArn` — are create-only on AWS too, neither `UpdateMembership`
        // nor that service's association API carrying a member for one.) An update arm retires
        // these entries, exactly as a tag arm retires a training dataset's `Tags`.
        cleanrooms_estate::CLEANROOMS_COLLABORATION => &[
            "AllowedResultRegions",
            "AnalyticsEngine",
            "AutoApprovedChangeRequestTypes",
            "CreatorDisplayName",
            "CreatorMLMemberAbilities",
            "CreatorMemberAbilities",
            "CreatorPaymentConfiguration",
            "DataEncryptionMetadata",
            "Description",
            "IsMetricsEnabled",
            "JobLogStatus",
            "Members",
            "QueryLogStatus",
            "Tags",
        ],
        cleanrooms_estate::CLEANROOMS_MEMBERSHIP => &[
            "CollaborationIdentifier",
            "DefaultJobResultConfiguration",
            "DefaultResultConfiguration",
            "IsMetricsEnabled",
            "JobLogStatus",
            "PaymentConfiguration",
            "QueryLogStatus",
            "Tags",
        ],
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM => &[
            "Description",
            "InferenceContainerConfig",
            "KmsKeyArn",
            "RoleArn",
            "Tags",
            "TrainingContainerConfig",
        ],
        cleanrooms_estate::CLEANROOMSML_CONFIGURED_MODEL_ALGORITHM_ASSOCIATION => &[
            "ConfiguredModelAlgorithmArn",
            "Description",
            "MembershipIdentifier",
            "PrivacyConfiguration",
            "Tags",
        ],
        // The four Clean Rooms COLLABORATION-CONTENT types. What each one's own `Update…` takes
        // is applied in place ([`crate::state::provisioner::cleanrooms_tables`]), and what it
        // does not is here rather than reported as applied by nothing: a published analysis is
        // fixed but for its description, an association keeps the table it points at, and a
        // privacy budget template's refresh and its budget TYPE are fixed when it is created —
        // so a declaration restating one of those asks for a resource configured that way,
        // which CloudFormation gets by replacing the one it has. Each type's `Tags` are here for
        // the reason a training dataset's are: Clean Rooms does change a resource's tags in
        // place, through its own `TagResource`/`UntagResource`, but no arm of
        // [`crate::state::provisioner`] calls them for these types yet. (Each type's own name is
        // read from [`name_is_create_only`], and the parts of the three membership-scoped
        // identities are create-only by construction.)
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE => &["Tags"],
        cleanrooms_tables::CLEANROOMS_CONFIGURED_TABLE_ASSOCIATION => {
            &["ConfiguredTableIdentifier", "Tags"]
        }
        cleanrooms_tables::CLEANROOMS_ANALYSIS_TEMPLATE => {
            &["AnalysisParameters", "Format", "Source", "Tags"]
        }
        cleanrooms_tables::CLEANROOMS_PRIVACY_BUDGET_TEMPLATE => {
            &["AutoRefresh", "PrivacyBudgetType", "Tags"]
        }
        // Everything a CloudHSM cluster is made with is fixed once that service has placed it:
        // the subnets, the mode and the HSM type are all members of `CreateCluster`, and the one
        // call that changes a cluster afterwards (`ModifyCluster`) takes the HSM type alone and
        // no placement at all — so a declaration restating any of them asks for a DIFFERENT
        // cluster, which CloudFormation replaces. Its `Tags` are here for the reason a training
        // dataset's are: that service does change a cluster's tags in place, through its own
        // `TagResource`/`UntagResource`, but no arm of [`crate::state::provisioner`] calls them
        // for this type yet — so a changed tag set is applied by replacing the cluster, whose
        // create carries the tags, rather than reported as applied by nothing. A tag arm retires
        // that entry.
        CLOUDHSM_CLUSTER => &[
            "BackupRetentionPolicy",
            "HsmType",
            "Mode",
            "NetworkType",
            "SourceBackupId",
            "SubnetIds",
            "Tags",
        ],
        // An asset model keeps the KIND of model it was created as: `assetModelType` is a
        // member of `CreateAssetModel` ("you can create three types of asset models,
        // ASSET_MODEL, COMPONENT_MODEL, or an INTERFACE", which fixes what the model can be
        // used for) and of no member of `UpdateAssetModel`, whose parameters are the model's
        // name, description, external id and whole definition — so a declaration naming
        // another kind asks for a DIFFERENT asset model, which CloudFormation replaces.
        IOTSITEWISE_ASSET_MODEL => &["AssetModelType"],
        // A hypervisor keeps the encryption key it was imported with: `KmsKeyArn` is a member
        // of `ImportHypervisorConfiguration` and of no member of `UpdateHypervisor` (which
        // takes the host, the credentials, the name and the log group), so a declaration
        // restating it asks for a different hypervisor.
        BACKUP_GATEWAY_HYPERVISOR => &["KmsKeyArn"],
        // An analyzer keeps the KIND it was created as: `type` is a member of `CreateAnalyzer`
        // ("the type of analyzer to create", which fixes the zone of trust it monitors) and of
        // no member of `UpdateAnalyzer`, whose one member beside the analyzer's name is the
        // configuration — so a declaration naming another kind asks for a different analyzer,
        // which CloudFormation replaces. (Its NAME is in that position through
        // [`name_is_create_only`]: no call of that service renames an analyzer. An ARCHIVE
        // RULE's name is too, `UpdateArchiveRule` addressing a rule BY that name, and its
        // criteria are the one property that call can restate.)
        crate::state::provisioner::access_analyzer::ACCESSANALYZER_ANALYZER => &["Type"],
        // An archive rule belongs to the analyzer it was created on: `analyzerName` is the URI
        // label of `CreateArchiveRule`, of `UpdateArchiveRule` and of `DeleteArchiveRule`
        // alike, so no call of that service moves a rule to another analyzer and a declaration
        // naming one asks for a different rule.
        crate::state::provisioner::access_analyzer::ACCESSANALYZER_ARCHIVE_RULE => {
            &[crate::state::provisioner::access_analyzer::ANALYZER_NAME_PROPERTY]
        }
        // A retention rule retains the ONE resource type it was created for: `ResourceType` is
        // a member of `CreateRule`, and `UpdateRule`'s member of that name is documented
        // "currently not supported. You can't update a retention rule's resource type after
        // creation" — so a declaration naming another type asks for a different rule.
        RBIN_RULE => &["ResourceType"],
        // A customer managed permission keeps the NAME it was created under and the ONE
        // resource type it applies to: both are members of `CreatePermission` and of no member
        // of `CreatePermissionVersion`, which takes the permission's ARN and the policy
        // template alone (`smithy_query(query="operation",operation="CreatePermission,\
        // CreatePermissionVersion")` on RAM's model) — so a declaration naming another name or
        // another resource type asks for a different permission.
        crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION => {
            &["Name", "ResourceType"]
        }
        // An attachment of a managed permission to a share IS the pair it binds: RAM publishes
        // no call that re-points one at another share or another permission — an attach makes a
        // new attachment and a detach takes one away — so a declaration naming another member
        // of the pair asks for a different attachment.
        crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION_ASSOCIATION => {
            crate::state::provisioner::ram_resource_sharing::RAM_PERMISSION_ASSOCIATION_IDENTITY
        }
        // A lifecycle policy keeps the KIND of default policy it was created as: `DefaultPolicy`
        // is a member of `CreateLifecyclePolicy` ("Specify the type of default policy to
        // create") and of no member of `UpdateLifecyclePolicy`, whose `PolicyDetails` is
        // documented "You cannot update the policy type or the resource type" — so a
        // declaration naming another kind asks for a different policy.
        DLM_LIFECYCLE_POLICY => &["DefaultPolicy"],
        // A HealthOmics REFERENCE STORE keeps everything it was created with: that service
        // publishes no call that changes one at all, so a declaration stating another description
        // or another encryption configuration asks for a different store.
        crate::state::provisioner::omics_resources::OMICS_REFERENCE_STORE => {
            &["Description", "SseConfig"]
        }
        // A SEQUENCE STORE keeps the encryption settings, the ETag algorithm family and the S3
        // access configuration it was created with: each is a member of `CreateSequenceStore`
        // and none of them is one `UpdateSequenceStore` applies to a store that exists (which
        // takes the store's name, description, fallback location and propagated tag keys —
        // `smithy_query(query="operation",operation="CreateSequenceStore,UpdateSequenceStore")`)
        // — so a declaration stating one of them differently asks for a different store.
        crate::state::provisioner::omics_resources::OMICS_SEQUENCE_STORE => {
            &["ETagAlgorithmFamily", "S3AccessConfig", "SseConfig"]
        }
        // A RUN CACHE keeps the S3 location its cached task outputs live under and the account
        // that owns that bucket: both are members of `CreateRunCache` and of no member of
        // `UpdateRunCache` (which takes the cache's name, description and behaviour) — so a
        // declaration stating either differently asks for a different cache.
        crate::state::provisioner::omics_resources::OMICS_RUN_CACHE => {
            &["CacheBucketOwnerId", "CacheS3Location"]
        }
        // A WORKFLOW keeps the definition it runs, the engine that runs it, the entry point
        // inside it, the parameters it takes and the accelerators it asks for: each is a member
        // of `CreateWorkflow` and of no member of `UpdateWorkflow` (which takes the workflow's
        // name, description and storage) — so a declaration stating one of them differently asks
        // for a different workflow.
        crate::state::provisioner::omics_resources::OMICS_WORKFLOW => {
            &["Accelerators", "DefinitionUri", "Engine", "Main", "ParameterTemplate"]
        }
        // A WORKFLOW VERSION keeps those same five, and the workflow and the version NAME it is
        // addressed by: `UpdateWorkflowVersion` takes the version's description and storage and
        // nothing else, and a version is addressed by its workflow's id and its own name — so a
        // declaration stating any of them differently asks for a different version.
        crate::state::provisioner::omics_resources::OMICS_WORKFLOW_VERSION => &[
            "Accelerators",
            "DefinitionUri",
            "Engine",
            "Main",
            "ParameterTemplate",
            "VersionName",
            "WorkflowId",
        ],
        // Each AWS Network Security Manager entity keeps the FIREWALL TYPE it was created for:
        // `firewallType` is a member of `CreateRule`, `CreateTemplate` and `CreatePolicy`, and
        // of no member of the matching `Update…` (each takes the entity's description and the
        // configuration or associations it enforces, and no firewall type —
        // `smithy_query(query="operation",operation="CreateRule,UpdateRule,CreateTemplate,\
        // UpdateTemplate,CreatePolicy,UpdatePolicy,CreateScope,UpdateScope")`) — so a
        // declaration naming another firewall type asks for a different entity, which
        // CloudFormation replaces. (Each entity's NAME is in that position through
        // [`name_is_create_only`]: no call of that service renames one. A SCOPE declares no
        // firewall type at all; what it has in that position beside its name is its
        // SPECIALIZED TYPE and the tag set below.)
        //
        // Their `Tags` are here for the same reason a training dataset's are rather than as an
        // exception: that service does change an entity's tags in place, through its own
        // `TagResource`/`UntagResource`, but no arm of [`crate::state::provisioner`] calls them
        // for these types yet — so a changed tag set is applied by replacing the entity, whose
        // create carries the tags, rather than reported as applied by nothing. A tag arm
        // retires these entries.
        NETWORK_SECURITY_MANAGER_RULE
        | NETWORK_SECURITY_MANAGER_TEMPLATE
        | NETWORK_SECURITY_MANAGER_POLICY => &["FirewallType", "Tags"],
        // A SCOPE's SPECIALIZED TYPE is in that same position: "This value is set when the
        // scope is created and can't be changed", and `UpdateScope` carries no member for it,
        // so a declaration stating another one asks for a different scope.
        NETWORK_SECURITY_MANAGER_SCOPE => &["SpecializedScopeType", "Tags"],
        // A Neptune Analytics graph keeps the replicas, the encryption key and the vector
        // index it was made with: each is a member of `CreateGraph` and of no member of
        // `UpdateGraph` (which takes the provisioned memory and the two flags), so a
        // declaration restating one asks for a different graph. (Its NAME is in the same
        // position through [`name_is_create_only`]: no call of that service renames a graph.)
        NEPTUNE_GRAPH_GRAPH => &[
            "KmsKeyIdentifier",
            "ReplicaCount",
            "VectorSearchConfiguration",
        ],
        // A snapshot is the capture of ONE graph: `graphIdentifier` is a member of
        // `CreateGraphSnapshot`, and that service publishes no call that changes a snapshot at
        // all, so a declaration naming another graph asks for a different snapshot.
        NEPTUNE_GRAPH_GRAPH_SNAPSHOT => &["GraphIdentifier"],
        // An Amazon CodeGuru Profiler PROFILING GROUP keeps the compute platform it was made
        // for: `computePlatform` is a member of `CreateProfilingGroup` and of no member of
        // `UpdateProfilingGroup` (which takes the agent orchestration alone), so a declaration
        // restating it asks for a group this stack can only make by creating it.
        //
        // Its `AgentPermissions`, its `AnomalyDetectionNotificationConfiguration` and its `Tags`
        // are here for the reason a Network Security Manager entity's tags are rather than as an
        // exception: that service does change each of them on a group that exists — through its
        // own `PutPermission`, `AddNotificationChannels`/`RemoveNotificationChannel` and
        // `TagResource`/`UntagResource` — but no arm of [`crate::state::provisioner`] calls them
        // on a CHANGE yet, so a changed value is applied by replacing the group, whose create
        // and its following calls carry all three, rather than reported as applied by nothing.
        // An in-place arm retires these entries. (Its `ProfilingGroupName` is in this position
        // through [`name_is_create_only`]: no call of that service renames a group.)
        CODEGURUPROFILER_PROFILING_GROUP => &[
            crate::state::provisioner::codeguruprofiler_profiling_groups::COMPUTE_PLATFORM_PROPERTY,
            "AgentPermissions",
            "AnomalyDetectionNotificationConfiguration",
            "Tags",
        ],
        // An Amazon Redshift Serverless NAMESPACE keeps the first database it was made with and
        // the IAM Identity Center application it was registered against: `dbName` and
        // `redshiftIdcApplicationArn` are members of `CreateNamespace` and of no member of
        // `UpdateNamespace` (which takes the admin credentials, the encryption keys, the IAM
        // roles and the log exports), so a declaration restating one asks for a different
        // namespace. Its `Tags` are here because that service's own `UntagResource` is not
        // served in this emulator, so a changed tag set is applied by replacing the namespace —
        // whose create carries the tags — rather than reported as applied by nothing; a tag arm
        // retires that entry. (Its NAME is create-only through [`name_is_create_only`]: no call
        // of that service renames a namespace.)
        crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_NAMESPACE => {
            &["DbName", "RedshiftIdcApplicationArn", "Tags"]
        }
        // A WORKGROUP is the compute of ONE namespace: `namespaceName` is a member of
        // `CreateWorkgroup` and of no member of `UpdateWorkgroup`, and that service publishes no
        // call that moves a workgroup to another namespace, so a declaration naming another one
        // asks for a different workgroup. Its `Tags` are here for the reason the namespace's
        // are.
        crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_WORKGROUP => {
            &["NamespaceName", "Tags"]
        }
        // A SNAPSHOT is the capture of ONE namespace, and nothing about it is changed in place
        // here: `namespaceName` is a member of `CreateSnapshot` alone, and that service's own
        // `UpdateSnapshot` — the one call that re-values a snapshot's retention — is not served
        // in this emulator, so a declaration restating the retention or the tag set is applied
        // by taking the snapshot again. An `UpdateSnapshot` arm retires the retention entry.
        crate::state::provisioner::redshift_serverless::REDSHIFT_SERVERLESS_SNAPSHOT => {
            &["NamespaceName", "RetentionPeriod", "Tags"]
        }
        // An Amazon AppFlow CONNECTOR PROFILE keeps the connector it is an instance of, that
        // connector's label and the key its credentials are encrypted with: `connectorType`,
        // `connectorLabel` and `kmsArn` are members of `CreateConnectorProfile` and of no member
        // of `UpdateConnectorProfile` (which takes the connection mode and the whole
        // `connectorProfileConfig`), so a declaration restating one asks for a different
        // profile. (Its NAME is create-only through [`name_is_create_only`]: no call of that
        // service renames a profile.)
        crate::state::provisioner::appflow_connector_profiles::APPFLOW_CONNECTOR_PROFILE => {
            &["ConnectorType", "ConnectorLabel", "KMSArn"]
        }
        // An Amazon AppFlow FLOW keeps the key its data is encrypted with: `kmsArn` is a member
        // of `CreateFlow` and of no member of `UpdateFlow` (which takes the whole definition and
        // a new description), so a declaration restating it asks for a different flow. (Its NAME
        // is create-only through [`name_is_create_only`]: no call of that service renames a
        // flow. Its `Tags` are not here — that service holds a flow's tags through its own
        // `TagResource`, which is where a changed set is applied — and neither is its
        // `FlowStatus`, which `StartFlow` and `StopFlow` move on a flow that exists.)
        crate::state::provisioner::appflow_flows::APPFLOW_FLOW => &["KMSArn"],
        // An Amazon AppFlow registered CONNECTOR keeps how it is provisioned:
        // `connectorProvisioningType` is a member of `RegisterConnector` and of no member of
        // `UpdateConnectorRegistration` (which takes a new description and the whole
        // `connectorProvisioningConfig`), so a declaration restating it asks for a different
        // registration. (Its LABEL is create-only through [`name_is_create_only`]: no call of
        // that service re-labels a registration, and the label is what identifies one.)
        crate::state::provisioner::appflow_connectors::APPFLOW_CONNECTOR => {
            &["ConnectorProvisioningType"]
        }
        // An Amazon AppIntegrations DATA INTEGRATION keeps everything it was created with but
        // its name and its description: `KmsKey`, `SourceURI`, `ScheduleConfig`,
        // `FileConfiguration` and `ObjectConfiguration` are members of
        // `CreateDataIntegration` and of no member of `UpdateDataIntegration` (which takes a
        // new `Name` and `Description` and nothing else), so a declaration restating one asks
        // for a DIFFERENT integration, which CloudFormation replaces.
        crate::state::provisioner::appintegrations_data_integrations::APPINTEGRATIONS_DATA_INTEGRATION => {
            &[
                "FileConfiguration",
                "KmsKey",
                "ObjectConfiguration",
                "ScheduleConfig",
                "SourceURI",
            ]
        }
        // An Amazon AppIntegrations APPLICATION keeps the NAMESPACE it was created in:
        // `Namespace` is a member of `CreateApplication` and of no member of
        // `UpdateApplication` (which takes the name, the description, the source configuration,
        // the iframe configuration, the permissions and the two scalars), so a declaration
        // restating it asks for a DIFFERENT application, which CloudFormation replaces.
        crate::state::provisioner::appintegrations_resources::APPINTEGRATIONS_APPLICATION => {
            &["Namespace"]
        }
        // The same service's EVENT INTEGRATION keeps the bus its events arrive on and the filter
        // that selects them: `EventBridgeBus` and `EventFilter` are members of
        // `CreateEventIntegration` and of no member of `UpdateEventIntegration` (which takes a
        // new `Description` and nothing else), so a declaration restating one asks for a
        // different integration. (Its NAME is create-only through [`name_is_create_only`]: no
        // call of that service renames an integration.)
        crate::state::provisioner::appintegrations_resources::APPINTEGRATIONS_EVENT_INTEGRATION => {
            &["EventBridgeBus", "EventFilter"]
        }
        // A Cloud Map SERVICE lives in the namespace its `NamespaceId` names, is of the kind
        // its `Type` states and has the custom health check its create configured: each is a
        // member of `CreateService` and of no member of `ServiceChange` (`UpdateService` takes
        // the description, the DNS records and the Route 53 health check), and that service
        // publishes no call that moves a service to another namespace — so a declaration
        // restating one of them asks for a DIFFERENT service, which CloudFormation replaces.
        crate::state::template::SERVICEDISCOVERY_SERVICE => {
            &["HealthCheckCustomConfig", "NamespaceId", "Type"]
        }
        // An INSTANCE is registered IN one service: `RegisterInstance$ServiceId` addresses the
        // instance rather than being a value of it, and Cloud Map publishes no call that moves
        // an instance to another service, so a declaration naming another service asks for a
        // different instance. (Its `InstanceId` is in the same position through
        // [`name_is_create_only`]: that id is what identifies the instance.)
        crate::state::template::SERVICEDISCOVERY_INSTANCE => {
            &[crate::state::template::SERVICEDISCOVERY_SERVICE_ID_PROPERTY]
        }
        // A PRIVATE DNS namespace's hosted zone is associated with the VPC its create named:
        // `Vpc` is a member of `CreatePrivateDnsNamespace` and of no member of
        // `PrivateDnsNamespaceChange` (that update takes the description and the SOA record), so
        // a declaration naming another VPC asks for a different namespace.
        crate::state::template::SERVICEDISCOVERY_PRIVATE_DNS_NAMESPACE => &["Vpc"],
        // A maintenance window TARGET belongs to the window it was registered with and is of
        // the kind the register stated: `WindowId` addresses the target rather than being a
        // value of it, and `ResourceType` is a member of the register and of no update
        // (`UpdateMaintenanceWindowTarget` takes the targets, the owner information, the name
        // and the description), so a declaration restating either asks for a different target.
        crate::state::provisioner::ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW_TARGET => {
            &["ResourceType", "WindowId"]
        }
        // A maintenance window TASK is in the same position: `WindowId` addresses the task
        // rather than being a value of it, and `TaskType` is a member of the register and of no
        // update (`UpdateMaintenanceWindowTask` takes what the task runs, its targets and the
        // concurrency it is held to), so a declaration restating either asks for a different
        // task.
        crate::state::provisioner::ssm_maintenance_windows::SSM_MAINTENANCE_WINDOW_TASK => {
            &["TaskType", "WindowId"]
        }
        // An OpsItem belongs to the SOURCE its create stated: `Source` is a member of
        // `CreateOpsItem` and of no member of `UpdateOpsItem`, so a declaration restating it
        // asks for a different item.
        crate::state::provisioner::ssm_ops_items::SSM_OPS_ITEM => &["Source"],
        // A resource policy is the policy OF the resource its `ResourceArn` names: that ARN
        // addresses the policy rather than being a value of it — every put and the delete take
        // it — so a declaration naming another resource asks for a different policy.
        crate::state::provisioner::ssm_resource_policies::SSM_RESOURCE_POLICY => {
            &["ResourceArn"]
        }
        // An Amplify UI Builder component, form or theme belongs to the app environment its
        // `AppId` and `EnvironmentName` name: both are URI labels of every call on one — the
        // create included — and that service publishes no call that moves an entity to another
        // app or environment, so a declaration restating either asks for a different entity.
        AMPLIFYUIBUILDER_COMPONENT | AMPLIFYUIBUILDER_FORM | AMPLIFYUIBUILDER_THEME => {
            &["AppId", "EnvironmentName"]
        }
        // An AWS Amplify BRANCH belongs to the app its `AppId` names: that id is the first URI
        // label of every call on a branch — the create included — and that service publishes no
        // call that moves a branch to another app, so a declaration restating it asks for a
        // different branch. (Its NAME is in the same position through [`name_is_create_only`]:
        // `UpdateBranch` addresses a branch BY its name and takes no new one.)
        AMPLIFY_BRANCH => &["AppId"],
        // An environment's encryption key and who manages its VPC endpoints are fixed when
        // Amazon MWAA makes it: both are members of `CreateEnvironment` and of no member of
        // `UpdateEnvironment`, so a declaration restating either asks for a different
        // environment.
        MWAA_ENVIRONMENT => &["EndpointManagement", "KmsKey"],
        // An Amazon EMR Serverless application keeps the ENGINE it runs: `type` is a member of
        // `CreateApplication` and of no call that reconfigures an application —
        // `UpdateApplication` takes every other member of the create — so a declaration restating
        // it asks for a different application. (Its `Name` is in that position too, which
        // [`name_is_create_only`] already holds every type to.)
        crate::state::provisioner::emr_serverless_applications::EMRSERVERLESS_APPLICATION => {
            crate::state::provisioner::emr_serverless_applications::EMRSERVERLESS_APPLICATION_REPLACEMENT_PROPERTIES
        }
        // An Amazon EMR on EKS virtual cluster keeps EVERYTHING its create made it with: the
        // container provider it registers a namespace of and the security configuration it runs
        // under are members of `CreateVirtualCluster`, while `UpdateVirtualCluster` takes only
        // the virtual cluster's scheduler configuration
        // (`smithy_query(query="operation",operation="UpdateVirtualCluster")` on that service's
        // model) — so a declaration restating either asks for a DIFFERENT virtual cluster. (Its
        // `Name` is in that position too, which [`name_is_create_only`] already holds every type
        // to.)
        crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER => {
            crate::state::provisioner::emr_containers_virtual_clusters::EMRCONTAINERS_VIRTUAL_CLUSTER_REPLACEMENT_PROPERTIES
        }
        // An Amazon EMR on EKS job template and security configuration keep EVERYTHING their
        // creates made them with: that service publishes no update of either resource at all, and
        // no call of its tag plane addresses one — so a declaration restating any property of
        // either, its `Tags` included, asks for a DIFFERENT resource
        // ([`crate::state::provisioner::emr_containers_estate`]).
        crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE => {
            crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_JOB_TEMPLATE_REPLACEMENT_PROPERTIES
        }
        crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION => {
            crate::state::provisioner::emr_containers_estate::EMRCONTAINERS_SECURITY_CONFIGURATION_REPLACEMENT_PROPERTIES
        }
        // A Kinesis Video stream's encryption key is fixed when that service makes the stream:
        // `KmsKeyId` is a member of `CreateStream` and of no call that reconfigures a stream, so
        // a declaration restating it asks for a different stream. A signaling channel's own TYPE
        // is in the same position: `ChannelType` is a member of `CreateSignalingChannel` and
        // `UpdateSignalingChannel` takes only the channel's `SingleMasterConfiguration`.
        KINESISVIDEO_STREAM => &["KmsKeyId"],
        KINESISVIDEO_SIGNALING_CHANNEL => &["Type"],
        // An Amazon WorkSpaces CONNECTION ALIAS is the connection string it redirects:
        // `CreateConnectionAlias` takes it and that service publishes no call that re-points an
        // alias at all, and the string "is globally reserved for your account" once an alias has
        // carried it — so a declaration restating it asks for a DIFFERENT alias.
        crate::state::provisioning::workspaces_resources::WORKSPACES_CONNECTION_ALIAS => {
            &["ConnectionString"]
        }
        // An IP ACCESS CONTROL GROUP keeps the DESCRIPTION its create gave it: `GroupDesc` is a
        // member of `CreateIpGroup` and of no call that changes a group — `UpdateRulesOfIpGroup`
        // takes the group's rules and nothing else — so a declaration restating it asks for a
        // group this stack can only make by creating it again. (Its `GroupName` is in that
        // position too, which [`name_is_create_only`] already holds every type to, and its
        // `UserRules` are the one property a group that exists takes anew.)
        crate::state::provisioning::workspaces_resources::WORKSPACES_IP_GROUP => &["GroupDesc"],
        // Each of the records a REST API is built out of is addressed BY the api that holds
        // it: `restApiId` is an `@httpLabel` of every call API Gateway publishes for a
        // resource, a method, a deployment and a stage — the create included — and that
        // service publishes no call that moves one to another api, so a declaration naming
        // another api asks for a DIFFERENT record, which is what that property's "Update
        // requires: Replacement" says. The rest of each row is the same reading of those
        // calls:
        //
        // * a RESOURCE is the path segment it adds under its parent, and the type publishes
        //   `ParentId` and `PathPart` with "Update requires: Replacement" too — every method
        //   on the resource and every deployment snapshot of the api was taken against the
        //   path those two make up, so a declaration restating either asks for a different
        //   resource;
        // * a METHOD is one verb on one resource: `resourceId` and `httpMethod` are the
        //   labels `UpdateMethod` addresses it by, and that call takes no new value for
        //   either;
        // * a DEPLOYMENT is an immutable snapshot released to one stage, and
        //   `UpdateDeployment`'s patch surface is its description alone — so the stage it
        //   releases to and the canary settings it is released with, both `CreateDeployment`
        //   members, are fixed when the snapshot is taken;
        // * a STAGE keeps the name `UpdateStage` addresses it by, which that call takes no
        //   new value for ([`name_is_create_only`] is what reads a stage's name in this
        //   position, so the row carries the api alone).
        //
        // Every other property of these types is one that patch call writes, so stating one
        // differently is a change to the record the stack already has
        // ([`crate::state::provisioning::apigateway_rest_api`]).
        APIGATEWAY_RESOURCE => &["ParentId", "PathPart", "RestApiId"],
        crate::state::provisioning::apigateway_rest_api::APIGATEWAY_METHOD => {
            &["HttpMethod", "ResourceId", "RestApiId"]
        }
        APIGATEWAY_DEPLOYMENT => &["DeploymentCanarySettings", "RestApiId", "StageName"],
        crate::state::provisioning::apigateway_rest_api::APIGATEWAY_STAGE => &["RestApiId"],
        // An api of that control plane is CLONED from another where its declaration names
        // one: `cloneFrom` is a member of `CreateRestApi` and of no member of the two calls
        // that change an api that exists — `UpdateRestApi`'s patch surface and `PutRestApi` —
        // so a declaration naming another api to clone asks for a different api. Everything
        // else about an api is what those two calls write.
        APIGATEWAY_REST_API => &["CloneFrom"],
        // An api's DOCUMENTATION is the same reading of those calls. A PART documents one
        // ENTITY of one api: `restApiId` is an `@httpLabel` of every call API Gateway publishes
        // for a part, and the entity it documents is `CreateDocumentationPart`'s `@required`
        // `location` — which `UpdateDocumentationPart` takes no pointer for, its patch surface
        // being the part's `properties` alone — so that service publishes no call that moves a
        // part to another entity or to another api, and a declaration restating either asks for
        // a DIFFERENT part, which CloudFormation replaces. A VERSION is a snapshot of the parts
        // of ONE api: `restApiId` addresses every call on one the same way and
        // `UpdateDocumentationVersion`'s patch surface is the snapshot's description, so a
        // declaration naming another api asks for a different snapshot. (The version's own
        // label is in that position through [`name_is_create_only`], which is what the naming
        // rules read a snapshot's name off; the part declares no name of its own, so that rule
        // has nothing to catch there.) Both types' remaining properties — the part's content and
        // the version's description — are what those patch calls write.
        APIGATEWAY_DOCUMENTATION_PART => &["Location", "RestApiId"],
        APIGATEWAY_DOCUMENTATION_VERSION => &["RestApiId"],
        // A gateway RESPONSE is the customization of ONE response type of ONE api, and that
        // pair is what addresses it: `restApiId` and `responseType` are the two `@httpLabel`s
        // of `PutGatewayResponse`, `GetGatewayResponse` and `DeleteGatewayResponse` alike, so
        // that service publishes no call that moves a customization to another api or to
        // another response type and a declaration restating either asks for a DIFFERENT
        // customization. (The resource is published under that same pair
        // ([`apigateway_gateway_response_identity`]), which is why the deployment replaces one
        // either way; this is what the PLAN says about it.) Its status code, parameters and
        // templates are the put's own body, so stating one differently is a change to the
        // customization the stack already has.
        APIGATEWAY_GATEWAY_RESPONSE => &["RestApiId", "ResponseType"],
        // An api KEY carries the VALUE it was minted with: `CreateApiKey` takes the `value` a
        // caller supplies for the key and the `generateDistinctId` that asks API Gateway to
        // generate one instead, and `UpdateApiKey`'s patch surface writes neither — that call
        // writes a key's description, its enabled flag, the customer it is billed to and the
        // stages it is valid for
        // (`smithy_query(query="operation",operation="CreateApiKey,UpdateApiKey")`) — so a
        // declaration restating either asks for a key with another value, which API Gateway
        // can only mint by creating one: that is what both properties' "Update requires:
        // Replacement" says. (The key's NAME is in that same position through
        // [`name_is_create_only`], and every property beside these three is one that patch
        // call writes, so stating one differently is a change to the key the stack already has
        // ([`crate::state::provisioning::apigateway_rest_api`]).)
        APIGATEWAY_API_KEY => &["GenerateDistinctId", "Value"],
        // An AUTHORIZER lives inside the api its `RestApiId` names, exactly as the records
        // above do: that id is an `@httpLabel` of every call API Gateway publishes for one —
        // `CreateAuthorizer`, `GetAuthorizer`, `UpdateAuthorizer` and `DeleteAuthorizer`
        // alike — and that service publishes no call that moves an authorizer to another api,
        // so a declaration naming another api asks for a DIFFERENT authorizer, which is what
        // that property's "Update requires: Replacement" says. Every other property of the
        // type is a pointer `UpdateAuthorizer`'s patch surface writes, so stating one
        // differently is a change to the authorizer the stack already has
        // ([`crate::state::provisioning::apigateway_rest_api`]) — its NAME included, which is
        // why [`name_is_create_only`] does not put that property in this position either.
        APIGATEWAY_AUTHORIZER => &["RestApiId"],
        // An api's PROTOCOL is fixed when API Gateway v2 makes it: `ProtocolType` is a member
        // of `CreateApi` and of no member of `UpdateApi` — and no other call of that service
        // changes an api's protocol — so a declaration stating another protocol asks for a
        // DIFFERENT api, which is what that property's "Update requires: Replacement" says.
        // Every other property of the type is one that patch takes, so stating one
        // differently is a change to the api the stack already has
        // (`crate::state::provisioner::update_apigatewayv2_api`).
        APIGATEWAYV2_API => &["ProtocolType"],
        // An integration, a route, a stage, a deployment and an authorizer each exist INSIDE
        // the api their `ApiId` names, and API Gateway v2 publishes no call that moves one to
        // another api — every call on one takes the api beside the resource's own identifier —
        // so a declaration naming another api asks for a different resource, which is what
        // that property's "Update requires: Replacement" says. A DEPLOYMENT is a snapshot
        // released to one stage besides: `CreateDeployment` takes that stage and
        // `UpdateDeployment` takes the description alone
        // (`crate::state::provisioner::ApiGatewayV2Child::create_only`).
        //
        // Each type whose identifier that service ASSIGNS publishes that identifier as a
        // READ-ONLY property, and for the types below a declaration stating one is the
        // resource's physical id
        // (`crate::state::provisioner::apigatewayv2_stated_identifier`) — an identity no call
        // of the type can move — so a declaration stating it differently asks for a resource
        // with another identity, which CloudFormation makes by replacing this one. (A STAGE
        // publishes no such property: it is addressed by the name its own declaration states.
        // An INTEGRATION's is in that position for the same reason, and a revision cannot
        // state it differently in any case: that type's provider deploys the declaration
        // WITHOUT the property, so neither revision's document carries it
        // (`crate::state::template::READ_ONLY_PROPERTIES`).)
        APIGATEWAYV2_STAGE => &["ApiId"],
        APIGATEWAYV2_INTEGRATION => &["ApiId", "IntegrationId"],
        APIGATEWAYV2_ROUTE => &["ApiId", "RouteId"],
        APIGATEWAYV2_AUTHORIZER => &["ApiId", "AuthorizerId"],
        APIGATEWAYV2_DEPLOYMENT => &["ApiId", "DeploymentId", "StageName"],
        // An INTEGRATION RESPONSE lives inside one integration of one api and a ROUTE
        // RESPONSE inside one route of one api: both labels address every call on the
        // resource, the create included, and API Gateway v2 publishes no call that moves one
        // to another integration, route or api — so a declaration naming another asks for a
        // different resource. A MODEL lives in its api the same way. Every other property of
        // the three is a member of their own patches
        // (`UpdateIntegrationResponse`, `UpdateRouteResponse`, `UpdateModel`), so stating one
        // differently is a change to the resource the stack already has — their own read-only
        // identifiers apart, which are in the position the four types above record.
        APIGATEWAYV2_INTEGRATION_RESPONSE => {
            &["ApiId", "IntegrationId", "IntegrationResponseId"]
        }
        APIGATEWAYV2_ROUTE_RESPONSE => &["ApiId", "RouteId", "RouteResponseId"],
        APIGATEWAYV2_MODEL => &["ApiId", "ModelId"],
        // A ROUTING RULE exists on the custom domain name its `DomainNameArn` names, and API
        // Gateway v2 publishes no call that moves one to another domain — the domain is an
        // `@httpLabel` of every call on a rule, the create included — so a declaration naming
        // another domain asks for a different rule, which is what that property's "Update
        // requires: Replacement" says. Every other property of the type is a member of
        // `PutRoutingRule`, so stating one differently is a change to the rule the stack
        // already has (`crate::state::provisioner::update_apigatewayv2_routing_rule`).
        APIGATEWAYV2_ROUTING_RULE => &[crate::state::provisioner::ROUTING_RULE_DOMAIN_NAME_ARN],
        // A VPC LINK's network interfaces sit in the subnets it was created in, governed by
        // the security groups it was created with, and API Gateway v2 publishes no call that
        // moves one: `UpdateVpcLink` takes the link's name alone. So a declaration stating
        // other subnets or other groups asks for a different link, which is what both
        // properties' "Update requires: Replacement" says
        // (`crate::state::provisioner::update_apigatewayv2_vpc_link` applies the name).
        APIGATEWAYV2_VPC_LINK => &["SecurityGroupIds", "SubnetIds"],
        // The MANAGED OVERRIDES are written onto the resources API Gateway v2 manages for the
        // api their `ApiId` names, and those are a different stage, route and integration for
        // every api — so a declaration naming another api asks for overrides on other
        // resources, which is what that property's "Update requires: Replacement" says. The
        // three override sets are each a member of the managed resource's own patch, so
        // stating one differently is a change applied in place
        // (`crate::state::provisioner::update_apigatewayv2_managed_overrides`).
        crate::state::provisioner::apigatewayv2_managed_overrides::APIGATEWAYV2_MANAGED_OVERRIDES => {
            &[crate::state::provisioner::MANAGED_OVERRIDES_API_ID]
        }
        // An AppSync custom domain is served with the certificate it was created with:
        // `certificateArn` is a member of `CreateDomainName`, `UpdateDomainName` takes the
        // description alone, and no other call of that service re-certifies a domain — so a
        // declaration naming another certificate asks for a different domain, which the
        // deployment replaces. (The MAPPING of an API onto a domain has none beyond its own
        // identity: its `ApiId` is what `AssociateApi` changes in place.)
        crate::state::provisioning::appsync_domain_names::APPSYNC_DOMAIN_NAME => {
            &["CertificateArn"]
        }
        // Every child of an AppSync GraphQL API lives UNDER the API its `ApiId` names: that id
        // is the first URI label of every call on the child — the create included — and that
        // service publishes no call that moves one to another API, so a declaration restating
        // it asks for a DIFFERENT resource. A RESOLVER is attached to one field of one type,
        // which `UpdateResolver` addresses it by and takes no new value for, so restating
        // either asks for a different resolver too. (A data source's NAME is in that same
        // position through [`name_is_create_only`]: `UpdateDataSource` addresses a data source
        // BY its name and takes no new one.)
        //
        // A CHANNEL NAMESPACE of an EVENT API is in exactly that position: its `ApiId` is the
        // first URI label of `CreateChannelNamespace`, `UpdateChannelNamespace` and
        // `DeleteChannelNamespace`, and AppSync publishes no call that moves a namespace to
        // another API — so a declaration naming another API asks for a different namespace,
        // which the deployment creates on that API and then takes away from the old one.
        APPSYNC_DATA_SOURCE
        | APPSYNC_FUNCTION_CONFIGURATION
        | APPSYNC_TYPE
        | APPSYNC_CHANNEL_NAMESPACE
        | APPSYNC_API_KEY => &[APPSYNC_API_ID_PROPERTY],
        // A SCHEMA is in that same position, and its `Id` is one more: that property is the
        // type's primary identifier — what the stack publishes the resource as and what a
        // client addresses it by — and `StartSchemaCreation` takes no new value for it, so a
        // declaration restating it asks for a different schema.
        APPSYNC_GRAPHQL_SCHEMA => &[
            APPSYNC_API_ID_PROPERTY,
            crate::state::template::APPSYNC_GRAPHQL_SCHEMA_ID_PROPERTY,
        ],
        // The LINK of a source API into a Merged API is the pair of APIs it joins:
        // `MergedApiIdentifier` is the first URI label of every call on an association and the
        // source API travels in the create alone — `UpdateSourceApiAssociation` takes the
        // description and the merge type and no member for either side — so a declaration
        // naming another API on either side asks for a DIFFERENT link.
        APPSYNC_SOURCE_API_ASSOCIATION => &[
            APPSYNC_MERGED_API_IDENTIFIER_PROPERTY,
            APPSYNC_SOURCE_API_IDENTIFIER_PROPERTY,
        ],
        // An API's CACHE is one more, and the two encryption flags are create-only on top of
        // it: each is a member of `CreateApiCache` and of no member of `UpdateApiCache`, which
        // is what "you cannot update this setting after creation" says of both — so a
        // declaration restating either asks for a different cache instance.
        APPSYNC_API_CACHE => &[
            APPSYNC_API_ID_PROPERTY,
            "AtRestEncryptionEnabled",
            "TransitEncryptionEnabled",
        ],
        APPSYNC_RESOLVER => &[
            APPSYNC_API_ID_PROPERTY,
            APPSYNC_TYPE_NAME_PROPERTY,
            APPSYNC_FIELD_NAME_PROPERTY,
        ],
        // A GraphQL API is of the KIND it was created as and is reachable from where its
        // create said: `apiType` and `visibility` are members of `CreateGraphqlApi` and of no
        // member of `UpdateGraphqlApi`, so a declaration restating either asks for a different
        // API. (Its NAME is not one of them: that update takes a new one — see
        // [`name_is_create_only`].)
        APPSYNC_GRAPHQL_API => &["ApiType", "Visibility"],
        // An AppConfig environment and configuration profile belong to the application their
        // `ApplicationId` names, and a profile reads its configuration from the source its
        // `LocationUri` and `Type` fix: each is a member of that type's create and of no
        // member of its update (`UpdateConfigurationProfile` takes neither `LocationUri` nor
        // `Type`), so a declaration restating one asks for a different resource. A deployment
        // strategy's `ReplicateTo` is the same case against `UpdateDeploymentStrategy`.
        APPCONFIG_ENVIRONMENT => &["ApplicationId"],
        APPCONFIG_CONFIGURATION_PROFILE => &["ApplicationId", "LocationUri", "Type"],
        APPCONFIG_DEPLOYMENT_STRATEGY => &["ReplicateTo"],
        // An experiment DEFINITION is scoped to the application, the environment and the
        // configuration profile its identifiers name, and runs the one feature flag its
        // `FlagKey` names: each is a member of `CreateExperimentDefinition` and of no member of
        // `UpdateExperimentDefinition`, so a declaration restating one asks for a different
        // definition. (Its NAME is in that position through [`name_is_create_only`], that
        // update taking no name either.)
        APPCONFIG_EXPERIMENT_DEFINITION => &[
            "ApplicationIdentifier",
            "ConfigurationProfileIdentifier",
            "EnvironmentIdentifier",
            "FlagKey",
        ],
        // An EXTENSION was created against the version its history stood at, which is the
        // optimistic lock `CreateExtension` takes and no member of `UpdateExtension`: a
        // declaration restating it asks for another version history, not for a change to this
        // extension. (Its NAME is in that position through [`name_is_create_only`], that update
        // taking no name either.)
        APPCONFIG_EXTENSION => &["LatestVersionNumber"],
        // An extension ASSOCIATION binds ONE version of ONE extension to ONE resource: each of
        // those three is a member of `CreateExtensionAssociation` and of no member of
        // `UpdateExtensionAssociation`, which takes the association's parameter values and
        // nothing else — so a declaration restating one asks for a different association. (The
        // type declares no name, so [`name_is_create_only`] has nothing to catch here.)
        APPCONFIG_EXTENSION_ASSOCIATION => &[
            "ExtensionIdentifier",
            "ExtensionVersionNumber",
            "ResourceIdentifier",
        ],
        // A hosted configuration VERSION is its content under the number AppConfig minted, and a
        // DEPLOYMENT is one rollout of one version into one environment: that service publishes
        // no call that edits either — `CreateHostedConfigurationVersion` and `StartDeployment`
        // are the only calls that make one, and the only other call on an existing deployment
        // stops it — so every property of both types is create-only and a declaration restating
        // any of them asks for a different resource, which the deployment replaces. The parts of
        // each type's composite identity are in that position for the second reason as well.
        APPCONFIG_HOSTED_CONFIGURATION_VERSION => &[
            "ApplicationId",
            "ConfigurationProfileId",
            "Content",
            "ContentType",
            "Description",
            "LatestVersionNumber",
            "VersionLabel",
        ],
        APPCONFIG_DEPLOYMENT => &[
            "ApplicationId",
            "ConfigurationProfileId",
            "ConfigurationVersion",
            "DeploymentStrategyId",
            "Description",
            "DynamicExtensionParameters",
            "EnvironmentId",
            "KmsKeyIdentifier",
        ],
        // An experiment RUN belongs to the application and the definition its identifiers name,
        // neither of which is a member of `UpdateExperimentRun`: a declaration re-pointing one
        // asks for a run of another experiment, not for a change to this one. (The type declares
        // no name, so [`name_is_create_only`] has nothing to catch here, and its `Tags` are
        // reconciled onto the run that exists rather than replacing it.)
        APPCONFIG_EXPERIMENT_RUN => &["ApplicationIdentifier", "ExperimentDefinitionIdentifier"],
        // A grant on a private CA is made WHOLE and cannot be edited: Amazon Web Services
        // Private CA publishes no call that changes one — `CreatePermission` refuses a
        // request that re-asserts the same CA, principal and account for another action set,
        // and the only way to a different grant is to revoke and grant again — so every
        // property of the type is create-only and a declaration restating any of them asks
        // for a different resource, which the deployment replaces. The two that are also the
        // parts of its composite identity are in that position for the second reason as well.
        ACMPCA_PERMISSION => &["Actions", "CertificateAuthorityArn", "Principal", "SourceAccount"],
        // A State Manager association may be paired with ONE node by the deprecated
        // `InstanceId`, which `CreateAssociation` takes and `UpdateAssociation` does not: the
        // node an association was created for cannot be changed on it, so a declaration
        // naming another node asks for a different association.
        SSM_ASSOCIATION => &["InstanceId"],
        // The operating system a PATCH BASELINE applies to is fixed when Systems Manager makes
        // it: `OperatingSystem` is a member of `CreatePatchBaseline` and of no member of
        // `UpdatePatchBaseline`, so a declaration restating it asks for a different baseline —
        // which CloudFormation replaces rather than updates.
        crate::state::provisioning::ssm_patch_baseline::SSM_PATCH_BASELINE => {
            &["OperatingSystem"]
        }
        // The event source an AWS Lambda EVENT SOURCE MAPPING reads, and how it reads it, are
        // fixed when Lambda makes the mapping: each is a member of
        // `CreateEventSourceMapping` and of no member of `UpdateEventSourceMapping`, and that
        // service publishes no call that re-points a mapping at another source — so a
        // declaration restating one of them asks for a DIFFERENT mapping, which
        // CloudFormation replaces rather than updates. Every other property of the type is a
        // member of that update, so stating one differently is a change to the mapping the
        // stack already has
        // ([`crate::state::provisioning::lambda_event_source_mapping::update`]). The type
        // declares no name, so [`name_is_create_only`] has nothing to catch here.
        crate::state::provisioning::lambda_event_source_mapping::LAMBDA_EVENT_SOURCE_MAPPING => {
            crate::state::provisioning::lambda_event_source_mapping::CREATE_ONLY_PROPERTIES
        }
        // A LAYER VERSION cannot be changed at all: AWS Lambda publishes no call that edits
        // one, and "each time you call PublishLayerVersion with the same layer name, a new
        // version is created" — so every property of the type is create-only and a declaration
        // restating any of them asks for a DIFFERENT version, which CloudFormation replaces by
        // publishing one ([`crate::state::provisioning::lambda_layer_version`]). Its
        // `LayerName` is among them for the same reason: the version is published UNDER that
        // layer, and no call moves one to another layer.
        crate::state::provisioning::lambda_layer_version::LAMBDA_LAYER_VERSION => {
            crate::state::provisioning::lambda_layer_version::CREATE_ONLY_PROPERTIES
        }
        // A FUNCTION URL is addressed by the function it is held on and the qualifier it is
        // held against: every call about one takes both, so a declaration stating either
        // differently is about a DIFFERENT URL, which CloudFormation deploys by creating one.
        // Its other properties are members of `UpdateFunctionUrlConfig`, so restating one is a
        // change to the URL the stack already has
        // ([`crate::state::provisioning::lambda_url::update`]).
        crate::state::provisioning::lambda_url::LAMBDA_URL => {
            crate::state::provisioning::lambda_url::CREATE_ONLY_PROPERTIES
        }
        // One STATEMENT of a layer version's policy cannot be changed at all: every property of
        // the type is a member of `AddLayerVersionPermission` and of no other call, so a
        // declaration restating any of them asks for a DIFFERENT statement — while a
        // RESOURCE-BASED POLICY is addressed by the resource it is held against, whose own
        // property is therefore the create-only one, the document itself being what the put
        // rewrites ([`crate::state::provisioning::lambda_resource_grants`]).
        crate::state::provisioning::lambda_resource_grants::LAMBDA_LAYER_VERSION_PERMISSION
        | crate::state::provisioning::lambda_resource_grants::LAMBDA_RESOURCE_POLICY => {
            crate::state::provisioning::lambda_resource_grants::kind_of(resource_type).map_or(
                &[][..],
                crate::state::provisioning::lambda_resource_grants::create_only_properties,
            )
        }
        // A SIGNING PROFILE cannot be changed: AWS Signer publishes no call that edits one, and
        // `PutSigningProfile` under a name the endpoint already holds is refused rather than
        // changing the profile stored — so the platform it signs under and the validity period its
        // signatures carry are fixed when it is created, and a declaration restating either asks
        // for a DIFFERENT profile, which CloudFormation replaces by creating one
        // ([`crate::state::provisioning::code_signing`]). Its tags are not among them: they are
        // the one part of such a profile that service's own tagging calls change. (A CODE SIGNING
        // CONFIGURATION has no create-only property at all: `UpdateCodeSigningConfig` takes every
        // input member of that type.)
        crate::state::provisioning::code_signing::SIGNER_SIGNING_PROFILE => {
            crate::state::provisioning::code_signing::PROFILE_CREATE_ONLY_PROPERTIES
        }
        // A FUNCTION VERSION is the same case for the members the PUBLISH itself is made of:
        // `PublishVersion` "creates a version from the current code and configuration of a
        // function" and AWS Lambda publishes no call that edits the snapshot it took, so the
        // function it is cut from, the description of the cut and the code digest it is pinned
        // to are create-only and a declaration restating one of them asks for a DIFFERENT
        // version — which CloudFormation replaces by publishing one
        // ([`crate::state::provisioning::lambda_version`]). The type's other two properties are
        // NOT among them: each is a call a client makes on a version that already exists, so
        // restating one is a change to the version the stack published and is applied by making
        // that call again ([`crate::state::provisioning::lambda_version::update`]). (The type
        // declares no name of its own, so [`name_is_create_only`] has nothing to catch here,
        // and the replacement's identity is the ARN the publish answers.)
        crate::state::provisioning::lambda_version::LAMBDA_VERSION => {
            crate::state::provisioning::lambda_version::CREATE_ONLY_PROPERTIES
        }
        // An event bus is created FOR a partner source or for nothing, and EventBridge
        // publishes no call that re-points one: `EventSourceName` is a member of
        // `CreateEventBus` and of no member of `UpdateEventBus`, so a declaration restating it
        // asks for a different bus.
        EVENTS_EVENT_BUS => &["EventSourceName"],
        // A rule lives ON one event bus: `PutRule` creates or updates the rule the name it
        // takes names ON the bus it takes, and EventBridge publishes no call that moves a rule
        // to another bus — putting the same rule name against a second bus makes a SECOND rule
        // there and leaves the first where it is. So a declaration restating `EventBusName`
        // asks for a different rule, which CloudFormation replaces rather than updates; the
        // resource and property types reference publishes the property with "Update requires:
        // Replacement". (Its `Name` is in that position through [`name_is_create_only`]; every
        // other property of the type is a member of that same put, or of the `PutTargets` the
        // provider reconciles a rule's targets with, so restating one is a change to the rule
        // the stack already has — `crate::state::provisioner::network_and_delivery`.)
        EVENTS_RULE => &["EventBusName"],
        // An event bus's resource policy statement is installed ON one bus under one
        // statement id: `PutPermission` takes both and EventBridge publishes no call that
        // moves a statement to another bus or renames one, so a declaration restating either
        // asks for a different grant — which CloudFormation replaces rather than updates.
        EVENTS_EVENT_BUS_POLICY => &["EventBusName", "StatementId"],
        // An archive records the events of ONE event bus: the type's `SourceArn` reaches
        // `CreateArchive` and no member of `UpdateArchive` — EventBridge publishes no call
        // that re-points an archive at another bus — so a declaration restating it asks for a
        // different archive, which CloudFormation replaces rather than updates. Every other
        // property of the type is a member of that update, so restating one is a change to the
        // archive the stack already has ([`crate::state::provisioner::event_buses`]). (A
        // CONNECTION, an API DESTINATION and a global ENDPOINT have no entry: every property
        // of each is a member of its own `Update…`, and each type's name is create-only
        // through [`name_is_create_only`].)
        EVENTS_ARCHIVE => &["SourceArn"],
        // A document's TYPE is fixed when Systems Manager makes it: `DocumentType` is a member
        // of `CreateDocument` and of no member of `UpdateDocument` — no call of that service
        // turns a command document into a runbook — and so is `Requires`, so a declaration
        // restating either asks for a different document. Every other property is a member of
        // that update, so stating one differently is a change to the document the stack
        // already has (`crate::state::provisioner::update_ssm_document`).
        crate::state::provisioner::ssm_documents::SSM_DOCUMENT => {
            &["DocumentType", "Requires"]
        }
        // An Amazon Cognito user pool's sign-in aliases and its username attributes and their
        // case sensitivity are fixed when the pool is made: each is a member of
        // `CreateUserPool` and of no member of `UpdateUserPool`, so a declaration restating
        // one asks for a different pool. (Its `Schema` is NOT one of them: the schema is
        // append-only on the pool that exists, and `AddCustomAttributes` is the call that adds
        // to it — `crate::state::provisioning::cognito_user_pool`.) An app client's secret
        // generation is the same case against `UpdateUserPoolClient`, and an identity
        // provider's type against `UpdateIdentityProvider`.
        //
        // The POOL each of those three belongs to is not among them, even though no update
        // call moves a resource between pools: a declaration naming another pool is reported
        // as a change that was NOT APPLIED, by the arm that would have made the call
        // (`cognito_user_pool`'s own `create_only_properties`), which is the same reading an
        // identity-pool role attachment moved to another pool gets. A resource server's
        // identifier and an identity provider's name are those resources' identities, which
        // `name_is_create_only` already covers.
        COGNITO_USER_POOL => &["AliasAttributes", "UsernameAttributes", "UsernameConfiguration"],
        COGNITO_USER_POOL_CLIENT => &["GenerateSecret"],
        COGNITO_USER_POOL_IDENTITY_PROVIDER => &["ProviderType"],
        // A USER of a pool keeps EVERY property but its own name: Amazon Cognito publishes no
        // call that takes the members `AdminCreateUser` does — the attributes the account is
        // created with, the data validated against them, the mediums the invitation is
        // delivered over, whether that invitation is sent at all, the alias it may take over
        // and the metadata handed to the pool's Lambda triggers are the create's own and of no
        // update's — so a declaration restating one asks for a user this stack can only make
        // by creating it. (Its `Username` is in that position through
        // [`name_is_create_only`], and the POOL it belongs to is the other half of its
        // identity, which no call moves it between.)
        COGNITO_USER_POOL_USER => &[
            "ClientMetadata",
            "DesiredDeliveryMediums",
            "ForceAliasCreation",
            "MessageAction",
            "UserAttributes",
            "UserPoolId",
            "ValidationData",
        ],
        // The two Amazon Cognito MANAGED LOGIN types keep the app client the resource is
        // assigned to and the pool that holds it: `ClientId` is a member of
        // `CreateManagedLoginBranding` and of `CreateTerms` and of neither update — no call of
        // that service re-assigns a style or a set of terms documents to another app client —
        // so a declaration restating it asks for a different resource. The pool is the first
        // part of each identity, which [`composite_identity_properties`] already covers, and a
        // `TermsName` is a member of `UpdateTerms`, so renaming the documents is applied to the
        // ones that exist. (The four CONFIGURATION types beside them take their create-only
        // properties from that same reading of their identities: every part of one is a part of
        // the record's address, and nothing else about any of them is fixed.)
        crate::state::provisioner::cognito_user_pool_bindings::COGNITO_MANAGED_LOGIN_BRANDING
        | crate::state::provisioner::cognito_user_pool_bindings::COGNITO_TERMS => {
            &["ClientId", "UserPoolId"]
        }
        // A rotation schedule IS the rotation configured on the secret its `SecretId` names:
        // `RotateSecret` takes that secret's id and there is no call that moves a rotation to
        // another secret, so a declaration naming another secret asks for a different
        // resource — which is what that property's "Update requires: Replacement" says.
        SECRETSMANAGER_ROTATION_SCHEDULE => &["SecretId"],
        // A resource POLICY is the same case: `PutResourcePolicy` takes the secret's id and
        // there is no call that moves a policy to another secret, so a declaration naming
        // another secret asks for a different resource.
        SECRETSMANAGER_RESOURCE_POLICY => &["SecretId"],
        // A log stream, a metric filter and a subscription filter each exist INSIDE the log
        // group their `LogGroupName` names, and Amazon CloudWatch Logs publishes no call that
        // moves one to another group — every call on one takes the group beside the child's
        // own name — so a declaration naming another group asks for a different resource,
        // which is what that property's "Update requires: Replacement" says.
        crate::state::provisioning::logs_resources::LOGS_LOG_STREAM
        | crate::state::provisioning::logs_resources::LOGS_METRIC_FILTER
        | crate::state::provisioning::logs_resources::LOGS_SUBSCRIPTION_FILTER => {
            &["LogGroupName"]
        }
        // An Amazon ECS task-definition REVISION is immutable: that service publishes no call
        // that edits one — `RegisterTaskDefinition` is the only way to state a configuration,
        // and it makes a NEW revision — so every property of the type carries "Update
        // requires: Replacement", and a declaration that states any of them differently asks
        // for a new revision rather than a change to the one the stack has.
        ECS_TASK_DEFINITION => &[
            "ContainerDefinitions",
            "Cpu",
            "EnableFaultInjection",
            "EphemeralStorage",
            "ExecutionRoleArn",
            "Family",
            "InferenceAccelerators",
            "IpcMode",
            "Memory",
            "NetworkMode",
            "PidMode",
            "PlacementConstraints",
            "ProxyConfiguration",
            "RequiresCompatibilities",
            "RuntimePlatform",
            "TaskRoleArn",
            "Volumes",
        ],
        // An AWS Batch job-definition REVISION is immutable in the same way: that service
        // publishes no call that edits one — `RegisterJobDefinition` is the only way to state
        // a configuration, and it makes a NEW revision under the name — so a declaration that
        // states any of these differently asks for a new revision, with its own ARN, rather
        // than a change to the one the stack has.
        BATCH_JOB_DEFINITION => &[
            "ConsumableResourceProperties",
            "ContainerProperties",
            "EcsProperties",
            "EksProperties",
            "NodeProperties",
            "Parameters",
            "PlatformCapabilities",
            "PropagateTags",
            "RetryStrategy",
            "SchedulingPriority",
            "Timeout",
            "Type",
        ],
        // An Amazon RDS DB INSTANCE is created with the database it hosts, the character sets
        // it stores text in, the master user it is reached as, whether its storage is
        // encrypted and under which key, the time zone its engine runs in, the system
        // identifier an Oracle instance carries, the cluster it joined and what it was created
        // FROM: each is a member of `CreateDBInstance` (or of the restore and read-replica
        // creates) and of no member of `ModifyDBInstance` — Amazon RDS publishes no call that
        // changes any of them on the instance that exists, which is why the update walk sends
        // none of them (`DB_INSTANCE_UPDATE_PROPERTIES_NOT_SENT`) — so a declaration restating
        // one asks for a DIFFERENT DB instance, which is what each property's "Update
        // requires: Replacement" says. Every other property of the type is one that
        // modification takes, so stating it differently is a change to the instance the stack
        // already has; `AvailabilityZone` is left out deliberately, since the resource
        // reference publishes it as an update with "some interruptions" rather than as a
        // replacement.
        RDS_DB_INSTANCE_TYPE => &[
            "CharacterSetName",
            "DBClusterIdentifier",
            "DBName",
            "DBSnapshotIdentifier",
            "DBSystemId",
            "KmsKeyId",
            "MasterUsername",
            "NcharCharacterSetName",
            "SourceDBInstanceIdentifier",
            "SourceDbiResourceId",
            "SourceRegion",
            "StorageEncrypted",
            "Timezone",
        ],
        // ---------------------------------------------------------------------------
        // Amazon EC2
        // ---------------------------------------------------------------------------
        //
        // Source for every row below: AWS's CloudFormation resource reference for the type —
        // the properties it publishes with "Update requires: `Replacement`" — read against the
        // calls Amazon EC2 publishes for changing a resource that exists
        // (`crate::state::provisioner::ec2_in_place`,
        // `crate::state::provisioning::ec2_vpc_network`). Each is a value fixed when that
        // service makes the resource: no call of it changes the block a VPC or a subnet is
        // addressed on, the zone a subnet is in, the VPC a subnet, a route table, a security
        // group or an endpoint belongs to, the description or the name a security group was
        // created with, the service an endpoint reaches, or the AMI, the key pair and the
        // placement an instance was launched with. So a declaration restating one asks for a
        // DIFFERENT resource, which CloudFormation replaces; every property NOT named here is
        // one the owning service takes a new value for on the resource that exists, which the
        // deployment applies in place.
        EC2_VPC => &["CidrBlock", "Ipv4IpamPoolId", "Ipv4NetmaskLength"],
        EC2_SUBNET => &[
            "AvailabilityZone",
            "AvailabilityZoneId",
            "CidrBlock",
            "Ipv4IpamPoolId",
            "Ipv4NetmaskLength",
            "Ipv6CidrBlock",
            "Ipv6CidrBlocks",
            "Ipv6IpamPoolId",
            "Ipv6Native",
            "Ipv6NetmaskLength",
            "OutpostArn",
            "VpcId",
        ],
        EC2_SECURITY_GROUP => &["GroupDescription", "GroupName", "VpcId"],
        EC2_ROUTE_TABLE => &["VpcId"],
        EC2_VPN_GATEWAY => &["AmazonSideAsn", "Type"],
        EC2_NAT_GATEWAY => &[
            "AllocationId",
            "ConnectivityType",
            "PrivateIpAddress",
            "SubnetId",
        ],
        EC2_EIP => &[
            "Address",
            "Domain",
            "IpamPoolId",
            "NetworkBorderGroup",
            "PublicIpv4Pool",
            "TransferAddress",
        ],
        EC2_VPC_ENDPOINT => &["ServiceName", "VpcEndpointType", "VpcId"],
        // A CLIENT VPN ENDPOINT's three create-only properties: "the address range cannot be
        // changed after the Client VPN endpoint has been created"
        // (`CreateClientVpnEndpointRequest$ClientCidrBlock`), and neither the authentication
        // options an endpoint checks clients against nor the transport protocol a session
        // speaks is a member of `ModifyClientVpnEndpoint` — the one call that reconfigures an
        // endpoint that exists — so a declaration restating one asks for a different endpoint.
        crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_ENDPOINT => {
            &["AuthenticationOptions", "ClientCidrBlock", "TransportProtocol"]
        }
        // An AUTHORIZATION RULE has no updatable property at all: Amazon EC2 publishes no
        // call that changes a rule that exists — the surface is the authorize that adds one
        // and the revoke that takes it off — so every property of the type is create-only and
        // a declaration restating any of them asks for a different rule.
        crate::state::provisioner::client_vpn::EC2_CLIENT_VPN_AUTHORIZATION_RULE => &[
            "AccessGroupId",
            "AuthorizeAllGroups",
            "ClientVpnEndpointId",
            "Description",
            "TargetNetworkCidr",
        ],
        // An attachment IS the pair of a VPC and a gateway, and its physical id is built from
        // the VPC half ([`vpc_gateway_attachment_identity`]) — so a declaration naming another
        // VPC names a different attachment, while the GATEWAY it puts on that VPC is swapped on
        // the attachment that exists.
        EC2_VPC_GATEWAY_ATTACHMENT => &["VpcId"],
        // A ROUTE is identified by the table it is in and the ONE destination it matches on,
        // which is what its physical id is built from ([`route_identity`]): restating either
        // names a different route, while the TARGET is `ReplaceRoute`'s to change on the route
        // that exists.
        EC2_ROUTE => &[
            "DestinationCidrBlock",
            "DestinationIpv6CidrBlock",
            "DestinationPrefixListId",
            "RouteTableId",
        ],
        // An ASSOCIATION is the binding between one subnet and one route table, and Amazon EC2
        // publishes no call that re-points one — `ReplaceRouteTableAssociation` makes a new
        // association, with a new id — so restating either side asks for a different
        // association.
        EC2_SUBNET_ROUTE_TABLE_ASSOCIATION => &["RouteTableId", "SubnetId"],
        // A TRANSIT GATEWAY ROUTE has no updatable property at all: the table it is in and the
        // destination it matches are the route it IS
        // ([`crate::state::provisioning::ec2_transit_gateway_route`]), and CloudFormation's
        // provider for the type publishes no update for the target either — the whole of a
        // route is fixed by the create that put it in the table — so a declaration restating
        // any of them asks for a DIFFERENT route, which CloudFormation replaces. (The type
        // declares no name of its own, so [`name_is_create_only`] has nothing to catch here.)
        crate::state::provisioning::ec2_transit_gateway_route::EC2_TRANSIT_GATEWAY_ROUTE => &[
            "Blackhole",
            "DestinationCidrBlock",
            "TransitGatewayAttachmentId",
            "TransitGatewayRouteTableId",
        ],
        // A security group RULE is the ONE permission it is: everything about it but its
        // DESCRIPTION is fixed when the authorize adds it, the only call that changes a rule
        // that exists being the one that writes its description.
        EC2_SECURITY_GROUP_INGRESS => &[
            "CidrIp",
            "CidrIpv6",
            "FromPort",
            "GroupId",
            "GroupName",
            "IpProtocol",
            "SourcePrefixListId",
            "SourceSecurityGroupId",
            "SourceSecurityGroupName",
            "SourceSecurityGroupOwnerId",
            "ToPort",
        ],
        EC2_SECURITY_GROUP_EGRESS => &[
            "CidrIp",
            "CidrIpv6",
            "DestinationPrefixListId",
            "DestinationSecurityGroupId",
            "FromPort",
            "GroupId",
            "IpProtocol",
            "ToPort",
        ],
        // A launch template is a versioned document: its launch DATA reaches the template that
        // exists as a new version of it, and only the name the template is known by is fixed.
        // (That name is also in this position through [`name_is_create_only`].)
        EC2_LAUNCH_TEMPLATE => &["LaunchTemplateName"],
        // An INSTANCE keeps the machine it was launched as: the image it boots, the subnet and
        // the zone it was placed in, the addresses and interfaces the launch gave it, the key
        // pair it admits and the placement it runs under are each a member of `RunInstances`
        // that no call changes afterwards.
        EC2_INSTANCE => &[
            "AdditionalInfo",
            "Affinity",
            "AvailabilityZone",
            "HostId",
            "HostResourceGroupArn",
            "ImageId",
            "Ipv6AddressCount",
            "Ipv6Addresses",
            "KeyName",
            // The launch template an instance was launched FROM is the machine it runs as: the
            // image, the type, the profile and the interfaces the launch read out of that
            // template version, none of which a call of that service re-reads for an instance
            // that exists. A declaration naming another template, or another version of one,
            // asks for an instance launched again.
            "LaunchTemplate",
            "NetworkInterfaces",
            "PlacementGroupName",
            "PrivateIpAddress",
            "SecurityGroups",
            "SubnetId",
            "Tenancy",
        ],
        // An elastic network INTERFACE is created in Amazon EC2 itself
        // ([`crate::state::provisioning::ec2_vpc_network`]), and the ids a declaration states
        // for the resources it names — its subnet, its security groups — are the ones those
        // services minted. Its own create-only properties are the ones no call of that service
        // changes on the interface that exists: the subnet it is in, the addresses the create
        // gave it and the kind of interface it is.
        EC2_NETWORK_INTERFACE => &[
            "EnablePrimaryIpv6",
            "InterfaceType",
            "Ipv6AddressCount",
            "PrivateIpAddress",
            "SecondaryPrivateIpAddressCount",
            "SubnetId",
        ],
        // An Amazon EBS VOLUME keeps the zone it is in, what it was created FROM and how it is
        // encrypted; its size, its performance and its attachment settings are `ModifyVolume`'s
        // to change.
        EC2_VOLUME => &[
            "AvailabilityZone",
            "Encrypted",
            "KmsKeyId",
            "OutpostArn",
            "SnapshotId",
        ],
        // An Amazon DynamoDB TABLE whose declaration seeds it from Amazon S3 keeps the source
        // it was filled from: `ImportSourceSpecification` declares an IMPORT, which is the
        // create that fills the table ([`crate::state::provisioning::dynamodb_table`] makes
        // that call), and DynamoDB publishes no call that imports into a table that already
        // exists — so a declaration naming another bucket, prefix, format or compression asks
        // for a DIFFERENT table, which CloudFormation replaces. (The table's NAME is in that
        // position through [`name_is_create_only`], which is what makes such a replacement one
        // CloudFormation refuses for a custom-named table —
        // [`crate::state::custom_named_replacement`].)
        crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE => {
            &[crate::state::provisioning::dynamodb_table::import_source::IMPORT_SOURCE_PROPERTY]
        }
        // An AWS Batch JOB QUEUE keeps the KIND of queue it is: `jobQueueType` is a member of
        // `CreateJobQueue` and of no part of `UpdateJobQueue` — which takes a queue's
        // priority, state, scheduling policy and ordered lists and nothing else — so a
        // declaration stating another kind asks for a DIFFERENT queue, which CloudFormation
        // replaces. Every other property of the type reaches the queue in place
        // ([`crate::state::provisioner::in_place_changes`]), and its NAME is in this position
        // through [`name_is_create_only`].
        BATCH_JOB_QUEUE => &["JobQueueType"],
        // An AWS Batch COMPUTE ENVIRONMENT keeps the kind of environment it is for the same
        // reason — `type` is a member of `CreateComputeEnvironment` and of no part of
        // `UpdateComputeEnvironment`, which takes an environment's state, compute resources,
        // service role, reserved vCPUs, update policy, context and ECS/EKS settings — and it
        // keeps its TAGS besides: that type's resource provider fixes its tag set when the
        // environment is made, so a declaration stating another tag value asks for a DIFFERENT
        // environment, which CloudFormation replaces and whose create carries the new set
        // (recorded behaviour, in the behavioral corpus `simparity-behavioral-aws-v1`, check
        // `batch__cloudformation__iam.compute-environment-tag-change-forces-replacement`). Its
        // NAME is in this position through [`name_is_create_only`], and every other property of
        // the type is a member of that update call.
        BATCH_COMPUTE_ENVIRONMENT => &["Tags", "Type"],
        // An AWS Batch SERVICE ENVIRONMENT is the same case: `serviceEnvironmentType` is a
        // member of `CreateServiceEnvironment` alone, `UpdateServiceEnvironment` taking an
        // environment's state and its capacity limits, so a declaration stating another type
        // asks for a different environment.
        BATCH_SERVICE_ENVIRONMENT => &["ServiceEnvironmentType"],
        // An AWS Batch CONSUMABLE RESOURCE is the same case again: `resourceType` — whether
        // the resource is replenished after a job completes — is a member of
        // `CreateConsumableResource` alone, `UpdateConsumableResource` taking the quantity the
        // resource holds and nothing else, so a declaration stating another kind asks for a
        // different resource. Its `TotalQuantity` reaches the resource in place
        // ([`crate::state::provisioner::in_place_changes`]), and its NAME is in this position
        // through [`name_is_create_only`].
        BATCH_CONSUMABLE_RESOURCE => &["ResourceType"],
        // The five Elastic Load Balancing v2 types keep what their create fixed, which the arm
        // that provisions them already names
        // ([`crate::state::provisioning::elastic_load_balancing::create_only_properties`], read
        // here rather than copied, so the walk's replacement decision and that arm's own
        // reading of a change it cannot apply in place cannot disagree): a load balancer's
        // scheme and family, a target group's traffic and the VPC it is in, the load balancer a
        // listener is on, the listener a rule is on. Each is a member of that type's create and
        // of no call Elastic Load Balancing publishes for the resource that exists, so a
        // declaration stating one differently asks for a DIFFERENT resource, which
        // CloudFormation replaces — a listener re-pointed at another load balancer and a rule
        // re-pointed at another listener included, neither type publishing a name for
        // [`name_is_create_only`] to catch. (Each type's own name is in that position too, and
        // every other property of the five reaches the resource in place through that arm's
        // modify calls.)
        ELB_LOAD_BALANCER | ELB_TARGET_GROUP | ELB_LISTENER | ELB_LISTENER_RULE
        | ELB_TRUST_STORE => {
            crate::state::provisioning::elastic_load_balancing::create_only_properties(
                resource_type,
            )
        }
        // An ACM CERTIFICATE keeps everything about WHAT it certifies: the names it covers,
        // how each of them is validated, the private CA that issues it and the key it is
        // generated with are members of `RequestCertificate` and of no call ACM publishes for a
        // certificate that exists — `UpdateCertificateOptions` takes its `Options` and nothing
        // else — so a declaration stating one of them differently asks for a DIFFERENT
        // certificate, which CloudFormation replaces. (Its transparency-logging preference and
        // its tags are the properties that reach the certificate in place, through
        // `crate::state::provisioner::acm_resources`; the type declares no name for
        // [`name_is_create_only`] to catch.)
        ACM_CERTIFICATE => &[
            "CertificateAuthorityArn",
            "DomainName",
            "DomainValidationOptions",
            "KeyAlgorithm",
            "ManagedBy",
            "SubjectAlternativeNames",
            "ValidationMethod",
        ],
        // An ACME ENDPOINT keeps the AUTHORIZATION BEHAVIOR it was created under and the
        // `CertificateTags` it stamps the certificates issued through it with. That tag list is
        // a member of `CreateAcmeEndpoint` and of no call ACM publishes for an endpoint that
        // exists, so a declaration restating it asks for a DIFFERENT endpoint. The
        // authorization behavior is create-only for the TYPE even though ACM's own
        // `UpdateAcmeEndpoint` publishes a member for it
        // (`smithy_query(operation="UpdateAcmeEndpoint")`): which of a type's properties are
        // fixed when the resource is made is the resource provider's, published per type by
        // that provider's schema, and it is not a function of the owning service's call
        // surface — a provider that does not hand a member to its service's update call fixes
        // that property at create time. Recorded behaviour, read from the plan of a change set
        // whose declared authorization behavior differs (in the behavioral corpus
        // `simparity-behavioral-aws-v1`, check `acm__cloudformation.deploy-cfn-acme-endpoint-\
        // authorization-behavior-replacement-rejected`, whose `Modify` carries `Replacement`
        // `True` with the one `Properties` target `AuthorizationBehavior` at
        // `RequiresRecreation` `Always`, against the `Contact` change of that same check
        // reported `Never` with `Replacement` `False`). (The contact requirement and the
        // certificate authority reach the endpoint in place through that call, and its own
        // `Tags` are reconciled through that service's tagging calls.)
        ACM_ACME_ENDPOINT => &["AuthorizationBehavior", "CertificateTags"],
        // A DOMAIN VALIDATION of such an endpoint keeps the ENDPOINT it authorizes and the
        // DOMAIN NAME it validates, `UpdateAcmeDomainValidation` carrying a member for neither
        // ([`crate::state::provisioner::acm_resources::ACME_DOMAIN_VALIDATION_REPLACEMENT_PROPERTIES`],
        // read here rather than copied, so the replacement decision and that arm's own reading
        // of a change it cannot apply cannot disagree). Its prevalidation configuration reaches
        // the validation in place through that call, under the condition
        // [`crate::state::template::conditionally_replacing_paths`] records, and its own `Tags`
        // are reconciled through that service's tagging calls.
        crate::state::provisioner::acm_resources::ACM_ACME_DOMAIN_VALIDATION => {
            crate::state::provisioner::acm_resources::ACME_DOMAIN_VALIDATION_REPLACEMENT_PROPERTIES
        }
        // An EXTERNAL ACCOUNT BINDING keeps every property but its tags, ACM publishing no
        // update of a binding at all
        // ([`crate::state::provisioner::acm_resources::ACME_EXTERNAL_ACCOUNT_BINDING_REPLACEMENT_PROPERTIES`],
        // read here rather than copied, so the replacement decision and that arm's own reading
        // of a change it cannot apply cannot disagree).
        crate::state::provisioner::acm_resources::ACM_ACME_EXTERNAL_ACCOUNT_BINDING => {
            crate::state::provisioner::acm_resources::ACME_EXTERNAL_ACCOUNT_BINDING_REPLACEMENT_PROPERTIES
        }
        // A trust store REVOCATION FILE keeps everything it was added with: Elastic Load Balancing
        // publishes no call that re-points one at another object or moves one to another trust
        // store — `AddTrustStoreRevocations` and `RemoveTrustStoreRevocations` are all there is —
        // so a declaration stating either property differently asks for a DIFFERENT revocation
        // file ([`crate::state::provisioning::elbv2_trust_store_revocation::TRUST_STORE_REVOCATION_REPLACEMENT_PROPERTIES`],
        // read here rather than copied, so the replacement decision and that arm's own reading of
        // a change it cannot apply cannot disagree).
        crate::state::provisioning::elbv2_trust_store_revocation::ELB_TRUST_STORE_REVOCATION => {
            crate::state::provisioning::elbv2_trust_store_revocation::TRUST_STORE_REVOCATION_REPLACEMENT_PROPERTIES
        }
        // A Resource Explorer VIEW keeps the SCOPE it was created for: `UpdateView` takes the
        // view's filters and its included properties and NOTHING else
        // (`smithy_query(query="operation",operation="UpdateView")` of that service's model), so
        // a declaration stating another scope asks for a view this stack can only make by
        // creating it again. Its `Tags` reach that service through its own tagging calls
        // ([`crate::state::provisioner::resource_explorer`]).
        crate::state::provisioner::resource_explorer::RESOURCE_EXPLORER_VIEW => &["Scope"],
        // A license CONFIGURATION keeps the DIMENSION it counts the license inventory by:
        // `UpdateLicenseConfiguration` takes its name, description, counts, rules, product
        // information and discovery setting and NOTHING else
        // (`smithy_query(query="operation",operation="UpdateLicenseConfiguration")` of that
        // service's model), so a declaration stating another counting type asks for a
        // configuration this stack can only make by creating it again. Its `Tags` reach that
        // service through its own tagging calls, as every other family's do
        // ([`crate::state::provisioner::license_manager::LICENSE_CONFIGURATION_REPLACEMENT_PROPERTIES`],
        // read here rather than copied, so the replacement decision and that family's own update
        // arm cannot disagree).
        crate::state::provisioner::license_manager::LICENSEMANAGER_LICENSE_CONFIGURATION => {
            crate::state::provisioner::license_manager::LICENSE_CONFIGURATION_REPLACEMENT_PROPERTIES
        }
        // A page of an API Portal product and the sharing policy on one each keep the PRODUCT
        // they were created under: `CreateProductPage` creates a page under the product its URI
        // names and `PutProductSharingPolicy` replaces the policy of the product its URI names,
        // neither call moving a child to another product — so a declaration naming another
        // product asks for a resource this stack can only make by creating it again
        // ([`crate::state::provisioner::apiportal_resources::APIPORTAL_CHILD_REPLACEMENT_PROPERTIES`],
        // read here rather than copied, so the replacement decision and those arms cannot
        // disagree). Their `Tags` reach that service through its own tagging calls, as every
        // other family's do.
        crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT_PAGE
        | crate::state::provisioner::apiportal_resources::APIPORTAL_PRODUCT_SHARING_POLICY => {
            crate::state::provisioner::apiportal_resources::APIPORTAL_CHILD_REPLACEMENT_PROPERTIES
        }
        // An `AWS::WAFv2::RuleGroup` keeps the CAPACITY it was created with: "you can't change
        // the capacity setting after you create a rule group" (`CreateRuleGroup$Capacity`), and
        // `UpdateRuleGroup` carries no such member at all
        // (`smithy_query(query="operation",operation="UpdateRuleGroup")`), so a declaration
        // stating another capacity asks for a rule group this stack can only make by creating it
        // again. The three parts of the type's primary identifier are create-only beside it, for
        // the reason every composite identity's parts are ([`composite_identity_properties`]);
        // the other three WAFv2 entity types declare no such property, so each keeps the parts of
        // its identity alone.
        WAFV2_RULE_GROUP => WAFV2_RULE_GROUP_REPLACEMENT_PROPERTIES,
        // An `AWS::WAFv2::IPSet` keeps the ADDRESS VERSION it was created for: `UpdateIPSet`
        // carries the set's addresses and no `IPAddressVersion` at all
        // (`smithy_query(query="operation",operation="UpdateIPSet")`), that member belonging to
        // `CreateIPSet` alone, so a declaration stating the other version asks for a set this
        // stack can only make by creating it again. The three parts of the type's primary
        // identifier are create-only beside it, as above.
        WAFV2_IP_SET => WAFV2_IP_SET_REPLACEMENT_PROPERTIES,
        _ => service_catalog_replacement_properties(resource_type)
            .unwrap_or_else(|| composite_identity_properties(resource_type)),
    }
}

/// The properties of an `AWS::WAFv2::RuleGroup` no rule group that exists can take a new value
/// for: the capacity its create fixed, and the three parts of the triple that identifies it.
const WAFV2_RULE_GROUP_REPLACEMENT_PROPERTIES: &[&str] = &["Capacity", "Name", "Id", "Scope"];

/// The properties of an `AWS::WAFv2::IPSet` no IP set that exists can take a new value for: the
/// address version its create fixed, and the three parts of the triple that identifies it.
const WAFV2_IP_SET_REPLACEMENT_PROPERTIES: &[&str] =
    &["IPAddressVersion", "Name", "Id", "Scope"];

/// The properties of this type the OWNING SERVICE cannot take back OFF a resource that already
/// exists: a declaration that DROPS one asks for a resource the one in force cannot become — no
/// call of that service clears it — so the deployment replaces the resource, while a declaration
/// that states it DIFFERENTLY is a change that service's update call applies to the resource the
/// stack has.
///
/// This is the other half of [`replacement_properties`], which holds the properties no NEW VALUE
/// of which a resource can take at all: there the recreation follows from any change, here only
/// from the property going away. A change to such a property is `Conditionally` recreating
/// rather than `Always` — "a change to this property causes the resource to be recreated… [t]o
/// determine the conditions for a `Conditionally` recreation, see the update behavior for that
/// property" — the condition being that the declaration no longer states it
/// ([`removal_replaces`]).
///
/// A type with no entry has no such property: each of its own is either create-only, updatable
/// to any value, or one the owning service can clear.
pub fn unclearable_properties(resource_type: &str) -> &'static [&'static str] {
    match resource_type {
        // An AWS Lambda FUNCTION cannot be UN-configured for durable execution: `DurableConfig`
        // is "configuration settings for durable functions", and AWS Lambda publishes no call
        // that takes that configuration off a function — an `UpdateFunctionConfiguration` that
        // names it changes only the members it names, and one that does not name it leaves the
        // configuration exactly where it was
        // (`service_com_amazonaws_lambda_awsgirapiservice::state::effective_durable_config`). So
        // a declaration that drops it asks for a function the one that exists cannot become, and
        // CloudFormation replaces the function; a declaration that states other durability
        // settings is applied to the function the stack already has
        // ([`crate::state::provisioning::lambda_function::update`]).
        "AWS::Lambda::Function" => &["DurableConfig"],
        _ => &[],
    }
}

/// Whether the declaration `now` asks for a resource the one `before` deployed cannot become by
/// DROPPING a property the owning service cannot clear ([`unclearable_properties`]).
///
/// The ONE reading of that condition, so the deployment's replacement decision
/// ([`crate::state::stack::declares_the_same_replacing_properties`]) and a change set's
/// `RequiresRecreation` detail cannot disagree about it.
pub fn removal_replaces(resource_type: &str, before: &Value, now: &Value) -> bool {
    unclearable_properties(resource_type)
        .iter()
        .any(|property| before.get(property).is_some() && now.get(property).is_none())
}

/// The create-only properties of the AWS Service Catalog types, which
/// [`replacement_properties`] above reads rather than listing inline.
///
/// A product's TYPE and its VERSION LIST are members of `CreateProduct` and of no call that
/// changes a product that exists (`UpdateProduct` takes the product's own fields and its tags),
/// so a declaration stating either differently asks for a DIFFERENT product; the flag that says
/// whether a restated version list replaces the existing versions is in that position for the
/// same reason. A CONSTRAINT is about one product in one portfolio and `UpdateConstraint` takes
/// neither id, so a declaration naming another product or portfolio asks for a different
/// constraint. A self-service action's DEFINITION TYPE is a member of its create alone,
/// `UpdateServiceAction` taking the action's name, description and definition. A portfolio has
/// no create-only property at all — every one of its own is a member of `UpdatePortfolio` — so
/// it has no row.
fn service_catalog_replacement_properties(resource_type: &str) -> Option<&'static [&'static str]> {
    if resource_type
        == crate::state::provisioner::service_catalog::SERVICECATALOG_CLOUDFORMATION_PRODUCT
    {
        return Some(&[
            "ProductType",
            "ProvisioningArtifactParameters",
            "ReplaceProvisioningArtifacts",
        ]);
    }
    if resource_type
        == crate::state::provisioner::service_catalog_service_actions::SERVICECATALOG_SERVICE_ACTION
    {
        return Some(&["DefinitionType"]);
    }
    crate::state::provisioner::service_catalog_constraints::Kind::of(resource_type)
        .map(|_| &["PortfolioId", "ProductId"] as &[&str])
}

/// The properties of one DECLARATION whose change recreates the resource because that
/// declaration asked for it: the "Update requires: `Replacement`" a property of the template
/// decides rather than the resource type.
///
/// A type may publish a property that says HOW an update is applied, and a value of it that
/// makes a change a REPLACEMENT — so whether a change recreates the resource is a function of
/// the declaration and not of the type alone. `AWS::SSM::Document`'s `UpdateMethod` is such a
/// property ([`crate::state::provisioner::ssm_documents::DOCUMENT_UPDATE_METHOD`]): under
/// `Replace`, a changed declaration asks for a NEW document rather than for a new version of
/// the one the stack has, so every property an update would otherwise have applied to the
/// existing document is one the deployment recreates it for — and the replacement takes a
/// generated name of its own like every other replaced resource
/// ([`crate::state::replacing_update::rename_replacements`]).
///
/// An EMPTY slice for every other type and for a declaration that asks for the method's other
/// value: nothing of the declaration then adds to what the type itself publishes.
pub fn declared_replacement_properties(
    resource_type: &str,
    properties: &Value,
) -> &'static [&'static str] {
    use crate::state::provisioner::ssm_documents;

    let asks_for_a_new_document = resource_type == ssm_documents::SSM_DOCUMENT
        && properties
            .get(ssm_documents::DOCUMENT_UPDATE_METHOD)
            .and_then(Value::as_str)
            == Some(ssm_documents::DOCUMENT_UPDATE_METHOD_REPLACE);
    if asks_for_a_new_document {
        return ssm_documents::UPDATED_DOCUMENT_MEMBERS;
    }
    &[]
}
