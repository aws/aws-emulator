// SPDX-License-Identifier: CC0-1.0

//! One entry per resource type this emulator really creates: which service owns the type,
//! and the create, update and delete calls that make its resources exist, change and stop
//! existing.
//!
//! This is the half of provisioning that is PER RESOURCE TYPE. The half that is not —
//! reconciling what a deployment declares against what the stack already has, deleting
//! what it replaced, and the in-process transport every one of these calls rides on —
//! is [`super::provisioning`], which owns the algorithm and reaches this module only
//! through [`provisioner_for`]. Adding a type is therefore a change to THIS file alone:
//! one arm in [`provisioner_for`] and the create/delete pair it names.
//!
//! A type with no entry here is left declared-only, which
//! [`super::provisioning`](crate::state::provisioning) documents: nothing is created in
//! any service, and the resource still carries the physical id and attributes
//! CloudFormation's documented naming rules give it.
//!
//! A deployment that re-declares a resource with a DIFFERENT configuration is applied
//! through the owning service's own update API ([`Provisioner::update`]), which is per
//! type for the same reason the create is: `AWS::SQS::Queue`'s configuration is its
//! attributes and its tags, so the change is a `SetQueueAttributes` plus a
//! `TagQueue`/`UntagQueue` ([`update_queue`]). A type with no arm there has nothing asked
//! of its service and the deployment reports the change as not applied, exactly as a type
//! with no create arm is left declared-only — never a stack that completed while the
//! caller's change went nowhere.
//!
//! How a create call is BUILT depends on what the type's properties are:
//!
//! * `AWS::KinesisFirehose::DeliveryStream`'s properties ARE `CreateDeliveryStream`'s own
//!   members, so the evaluated property document is the request, passed through verbatim
//!   with the one member CloudFormation decides (the name) set on the way out. That create
//!   is asynchronous and leaves the stream in a status in which it takes no data, so the
//!   resource's creation is held open until Amazon Data Firehose reports the stream `ACTIVE`
//!   ([`delivery_stream_readiness`]);
//! * `AWS::Glue::Job`'s are `CreateJob`'s own members the same way, with its tags the map
//!   that call takes; the `JobUpdate` that call's sibling `UpdateJob` "completely
//!   overwrites" a job definition with is that same document less the job's name, so one
//!   declaration serves this type's create and its in-place update alike;
//! * `AWS::CloudWatch::MetricStream`'s are `PutMetricStream`'s own members the same way,
//!   and that one call is documented "Creates or updates a metric stream" — so it is also
//!   this type's UPDATE, the one arm here that can apply a changed declaration to a
//!   resource the stack already has;
//! * `AWS::CloudWatch::Dashboard`'s three properties are `PutDashboard`'s own members,
//!   with the dashboard's name the one CloudFormation decides, its `DashboardBody` taken as
//!   the JSON TEXT the request carries, and its `Tags` the declaration's own tag list beside
//!   the ones CloudFormation propagates. That one call is documented "Creates a dashboard if
//!   it does not already exist, or updates an existing dashboard" — so it is this type's
//!   update as well as its create. Its `Tags` member applies on the CREATE alone, that
//!   member being documented as ignored when the call updates a dashboard that exists, so a
//!   later deployment's tag change reaches CloudWatch through that service's own
//!   `TagResource`/`UntagResource` ([`Provisioner::retag`]);
//! * `AWS::CodePipeline::Pipeline`'s are the same document, member for member: they
//!   are `PipelineDeclaration`'s members spelled with an upper-case initial, so
//!   [`camel_cased`] lower-cases each key's first letter and the document is the
//!   declaration — with each VALUE then read as the type that member is modelled as
//!   ([`modelled_declaration`]), a template stating every property value as a scalar of
//!   the author's own choosing;
//! * `AWS::ECR::PublicRepository`'s are NOT (`RepositoryName` and
//!   `RepositoryCatalogData.RepositoryDescription` against the API's `repositoryName` and
//!   `catalogData.description`), so its arm maps the members AWS's resource reference
//!   publishes one by one, and sends nothing for a property the template leaves out;
//! * the `AWS::OpenSearchServerless::*` types are the same case (`Name`/`Type`/`Policy`
//!   against `name`/`type`/`policy`), and a collection's identifier is one the OWNING
//!   service mints rather than a name the template asked for, so its arm answers that
//!   identifier and [`super::template::identity_is_service_assigned`] names the type it
//!   belongs to;
//! * `AWS::S3::Bucket`'s and `AWS::IAM::Role`'s reach services whose wire is not JSON at
//!   all, so those arms go through the official `aws-sdk-s3` / `aws-sdk-iam` clients over
//!   the same in-process callback ([`s3_client`], [`iam_client`]) and name the members
//!   they send one by one;
//! * `AWS::ECS::Cluster`'s are the same members under a different CASE — the Amazon ECS
//!   model spells them in lower camel case, and renames one (`ClusterSettings` sets
//!   `settings`) — so its arm names the properties `CreateCluster` takes and re-cases each
//!   value;
//! * `AWS::SQS::Queue`'s properties are the queue's ATTRIBUTES, named identically on both
//!   sides, so its arm passes them through as `CreateQueue`'s `Attributes` map, lifting
//!   out the two that are not attributes (the name CloudFormation decides, and the tag
//!   list the create takes as its own member);
//! * `AWS::KMS::Key`'s properties are `CreateKey`'s own members but for five: the key
//!   policy, which that call takes as the document's TEXT, and the four no member of it
//!   carries at all — the rotation of the key's material and whether the key is enabled,
//!   each applied through the KMS call that owns it, the rotation period that first one
//!   takes, and the waiting period the key's deletion is scheduled with;
//! * `AWS::KMS::Alias`'s two properties ARE `CreateAlias`'s own members, named identically
//!   on both sides: the alias name, which is this resource's physical id and so
//!   CloudFormation's to decide, and the `TargetKeyId` the alias is bound to — which the
//!   declaration states as a reference to the key, so what reaches KMS is the identifier
//!   KMS minted for it;
//! * `AWS::SageMaker::ModelPackageGroup`'s are its create's members EXCEPT ONE — a model
//!   group's resource policy is attached through SageMaker's own
//!   `PutModelPackageGroupPolicy` — so its arm passes the properties through and then makes
//!   that second call, the same pair a client makes;
//! * `AWS::SNS::Topic`'s are the topic's attributes in the same way, with the three that
//!   are not attributes lifted out (the name, the tag list and the data-protection policy,
//!   each a `CreateTopic` member of its own), the inline `Subscription` list made by
//!   `Subscribe` calls on the created topic, and `DeliveryStatusLogging` written as the
//!   per-protocol feedback attributes SNS names. A changed declaration reaches the topic
//!   that exists through the one call that writes an attribute of a live one
//!   ([`update_topic`]), its tags through that service's own tagging calls
//!   ([`retag_topic`]);
//! * `AWS::FIS::ExperimentTemplate`'s are the same members in lower camel case, but its
//!   `Targets` and `Actions` are MAPS keyed by names the template chose (as are a target's
//!   `ResourceTags` and `Parameters` and an action's `Parameters` and `Targets`), so its
//!   arm maps each modelled structure member by member and passes every caller-keyed map
//!   through as written. Its physical id is one the owning service ASSIGNS: FIS mints the
//!   experiment template's id, so that id — not a computed name — is what the stack reports
//!   for the resource;
//! * `AWS::WAFRegional::IPSet`'s two properties reach AWS WAF Classic through TWO calls,
//!   because that is how its API takes them: `CreateIPSet` takes the `Name`, each declared
//!   `IPSetDescriptors` entry is INSERTed by an `UpdateIPSet`, and both carry a change
//!   token of their own. Its identity is its owning service's too ("Ref returns the IPSet
//!   ID"), so its arm answers the `IPSetId` AWS WAF returned as the resource's physical id.
//! * the four `AWS::WAFv2::*` types — a web ACL, a rule group, an IP set and a regex
//!   pattern set — have properties that ARE their create's own members, named identically on
//!   both sides, so the evaluated document is the request with the name CloudFormation
//!   decides set on it. The few members the two sides spell DIFFERENTLY are rewritten both
//!   ways ([`wafv2_spelled`]): a byte-match statement's search value is a BLOB, which the
//!   wire carries base64-encoded while a template declares the bytes, and the ARN a
//!   reference statement names another entity by is `ARN` on the wire and `Arn` in a
//!   template. Each
//!   type's identity is WAF's own — its create assigns the entity `Id` and builds the ARN
//!   that carries the scope, the name and that id — so its arm answers both, and what the
//!   stack publishes for the resource is what `AssociateWebACL` and the `Get…` calls take.
//! * `AWS::WAFv2::WebACLAssociation` is none of those: it is no entity of WAF's own but the
//!   BINDING between a protected resource and one of those web ACLs, so its two properties
//!   are `AssociateWebACL`'s own two members and that one call is its whole deployment
//!   ([`associate_web_acl`]) — with the pair it bound as the resource's physical id, which
//!   is what makes `Ref` name which resource is protected by which web ACL.
//! * `AWS::Grafana::Workspace`'s properties are `CreateWorkspace`'s own members under
//!   DIFFERENT names — the type spells the workspace's own fields without the `workspace`
//!   prefix that API carries (`Name`/`Description`/`RoleArn`/`DataSources` against
//!   `workspaceName`/`workspaceDescription`/`workspaceRoleArn`/`workspaceDataSources`) —
//!   so its arm names the members the resource reference publishes one by one and sends
//!   nothing for a property the template leaves out. Its identity is that service's as
//!   well: Amazon Managed Grafana mints the workspace id its `Ref` returns.
//! * `AWS::EMR::Cluster`'s are mostly `RunJobFlow`'s own members (`ReleaseLabel`,
//!   `Applications`, `BootstrapActions`, `Tags`, the roles and the scalars), so they pass
//!   through verbatim; the two that are shaped differently are mapped — the per-role
//!   capacity properties of `Instances` onto the one `InstanceGroups` or `InstanceFleets`
//!   list the API takes, and a `Configurations` entry's `ConfigurationProperties` onto the
//!   API's `Properties`. Its identity is its owning service's as well ("Ref returns the
//!   cluster ID"), so its arm answers the `j-` job-flow id Amazon EMR minted as the
//!   resource's physical id;
//! * `AWS::GuardDuty::Detector`'s are the `CreateDetector` request's own members spelled
//!   with an initial capital (`Enable` / `enable`), all the way down, so its arm carries the
//!   whole evaluated document through the same re-casing [`lower_camel_members`] the ECS
//!   arm needs and lifts out the tag list, which the create takes as a map. A detector's id
//!   is GuardDuty's OWN to mint — `CreateDetector` takes no identifier and answers with
//!   `detectorId` — so, as for the FIS, AWS WAF Classic and Amazon EMR types above, what
//!   the stack reports for the resource is the id that create answered with.
//! * `AWS::GuardDuty::IPSet`'s are `CreateIPSet`'s own members spelled the same way, with
//!   the detector the list hangs off addressing the call rather than travelling in its
//!   body, and the list's NAME taken from the naming rules so a declaration that names none
//!   still creates a list. An IPSet's id is GuardDuty's OWN to mint — `CreateIPSet` takes no
//!   identifier and answers with `ipSetId` — so what the stack reports for the resource is
//!   the id that create answered with, which is what `GetIPSet` resolves.
//! * `AWS::EC2::VPC`'s and `AWS::EC2::Subnet`'s are `CreateVpc`'s and `CreateSubnet`'s own
//!   members under the same names ([`EC2_VPC_CREATE_MEMBERS`],
//!   [`EC2_SUBNET_CREATE_MEMBERS`]), walked against those catalogues by the same
//!   [`query_members`] the Amazon RDS arms use — every one of them a scalar — so a property
//!   neither catalogue holds is REFUSED the way theirs refuse one. Each
//!   type's identity is Amazon EC2's OWN — neither create takes an identifier, and each
//!   answers the `vpc-…`/`subnet-…` id it assigned, which is what that type's `Ref`
//!   returns — so a stack's outputs carry ids EC2 really holds those resources for. The
//!   properties that are not members of either create are each the call that owns them: a
//!   VPC's two DNS switches and a subnet's launch-time switches are `ModifyVpcAttribute`
//!   and `ModifySubnetAttribute`, one attribute per call ("You can only modify one
//!   attribute at a time"), and the tag set is `CreateTags`, the one EC2 call that admits
//!   the reserved `aws:cloudformation:*` keys from a service provisioning on a caller's
//!   behalf. `CreateVpc` answers a VPC `pending` and `DescribeVpcs` reports it `available`
//!   once that service's own clock makes the move due, which is EC2's transition and not a
//!   wait on the creation: the resource the create answered exists and takes the calls made
//!   on it (a subnet is created in it straight away), exactly as the DB instance an
//!   `AWS::RDS::DBInstance` creates is reported created while Amazon RDS still has it
//!   `creating`.
//! * `AWS::EC2::SecurityGroup`'s are `CreateSecurityGroup`'s own members
//!   ([`EC2_SECURITY_GROUP_CREATE_MEMBERS`]) beside the NAME CloudFormation decides, which
//!   that call requires and the type leaves optional, and the two INLINE RULE lists, which
//!   are not members of the create at all: a group is created with no inbound rule and each
//!   declared rule is one permission of the authorize call for its direction
//!   ([`security_group_rule_parameters`]). Its identity is Amazon EC2's own as well — the
//!   create takes no id and answers the `sg-…` one it assigned, which is what "Ref returns
//!   the ID of the security group" names — and its tag set reaches EC2 through the same
//!   `CreateTags` a VPC's does.
//! * `AWS::RDS::DBInstance`'s and `AWS::RDS::DBSubnetGroup`'s are the members
//!   `CreateDBInstance` / `CreateDBSubnetGroup` take, named identically on both sides
//!   except the two Amazon RDS spells differently (`VPCSecurityGroups` is
//!   `VpcSecurityGroupIds`, `CustomIAMInstanceProfile` is `CustomIamInstanceProfile`), so
//!   each arm walks the declaration against its create's member catalogue
//!   ([`CREATE_DB_INSTANCE_MEMBERS`], [`CREATE_DB_SUBNET_GROUP_MEMBERS`], taken from that
//!   service's own model) and writes each member as the awsQuery form carries it — a list
//!   under the element name its list member's `@xmlName` fixes
//!   (`SubnetIds.SubnetIdentifier.1`). A property the catalogue does not carry is REFUSED,
//!   except the few that are members of a DIFFERENT call and are documented as such
//!   ([`DB_INSTANCE_PROPERTIES_NOT_SENT`]). Both identities are CloudFormation's — "Ref
//!   returns the DBInstanceIdentifier" / "the DBSubnetGroupName" — so each arm sets that
//!   member from the resource's physical id, and the DB instance's published endpoint,
//!   ARN and resource id are replaced by the ones Amazon RDS answered with, since those
//!   are the values a client reaches the database through.
//! * `AWS::RDS::DBParameterGroup`'s and `AWS::RDS::DBClusterParameterGroup`'s are their
//!   creates' own members read the same way ([`ParameterGroupCalls`]), with the one property
//!   Amazon RDS spells differently renamed (`Family` is `DBParameterGroupFamily`) and the
//!   name CloudFormation decides set on the way out — each type's `Ref` returns its group's
//!   name. The two declare the same document under different member and action names, so one
//!   arm serves both. Their `Parameters` MAP is no member of either create: a group's
//!   parameter values are written by the modify a client makes next, so the arm makes that
//!   second call ([`modify_parameters`]) in the batches that request's own bound admits —
//!   which is also this type's UPDATE, the modify being the one call of either group's API
//!   that writes a parameter value ([`update_parameter_group`]).
//! * `AWS::Events::Rule`'s are `PutRule`'s own members, spelled identically, with two
//!   exceptions: `EventPattern` is a template DOCUMENT where the request takes the JSON
//!   TEXT of one, and `Targets` is no `PutRule` member at all — a rule's targets are
//!   installed by the `PutTargets` a client makes next, so the arm makes that second call
//!   ([`install_targets`]), maps each declared target against `Target`'s own members and
//!   fails the resource on a target EventBridge reports as a failed entry. `PutRule` is
//!   documented "Creates or updates the specified rule", so it is also this type's UPDATE,
//!   with the declared target list reconciled against the installed one.
//! * `AWS::SSM::Parameter`'s are `PutParameter`'s own members the same way, with the name
//!   CloudFormation decides set on the way out and the declared tag MAP sent as the
//!   `[{Key, Value}]` list that request takes. That one call is "Create or update a
//!   parameter in Parameter Store", so `Overwrite` makes it this type's update too.
//! * `AWS::Cognito::UserPoolGroup`'s are `CreateGroup`'s own members, spelled identically on
//!   both sides (`UserPoolId`, `GroupName`, `Description`, `Precedence`, `RoleArn`), so the
//!   evaluated properties are the request with the one member CloudFormation decides (the
//!   group's name, which is this resource's physical id) set on the way out. A group's
//!   identity is a PAIR — the pool that holds it and its name — so every call of its arm
//!   carries the declared `UserPoolId` beside that name, and a declaration that moves the
//!   group to another pool is no in-place change: `UpdateGroup` changes only the three
//!   configuration members, so such a deployment reports the change as not applied.
//! * the two `AWS::S3Vectors::*` types' properties are their creates' own members with a
//!   lower-case initial, and each type's IDENTITY is its own ARN rather than a name: `Ref`
//!   returns the vector bucket's `bucket/<name>` ARN and the index's
//!   `bucket/<bucket>/index/<name>` one, so the names each create carries are read back off
//!   that ARN ([`vector_bucket_name`], [`vector_index_identity`]) and the delete and the
//!   drift read address the resource by the ARN itself.
//! * the two `AWS::Scheduler::*` types' properties ARE their creates' own members, spelled
//!   identically all the way down, with the name CloudFormation decides carried in the URI
//!   those `restJson1` operations bind it to — so each arm passes the evaluated property
//!   document through, a group's declared tags beside the ones CloudFormation gives it. A
//!   schedule is keyed by its name AND the group holding it
//!   ([`scheduled_group_of`]), so its delete and its drift read carry both. The same
//!   document is what a CHANGED declaration reaches that service as: `UpdateSchedule`
//!   overrides a schedule with every value the request states, and a group's tags — its one
//!   property no call changes on a group that exists — reach it through its own tagging
//!   calls ([`retag_schedule_group`]).
//! * the two `AWS::MSK::*` cluster types' properties are their creates' own members in
//!   lower camel case, so each arm walks the evaluated document ([`msk_members`]) with the
//!   one member whose API spelling is not a case change renamed
//!   ([`MSK_RENAMED_MEMBERS`]); a serverless cluster's two configuration properties go
//!   under the `serverless` body `CreateClusterV2` takes, whose `VpcConfigs` entries are
//!   mapped by name. Each type's identity is the `ClusterArn` Amazon MSK mints ("Ref
//!   returns the ARN of the cluster"), so that ARN — not a computed name — is what the
//!   stack reports for the resource, and the delete and the drift read address the cluster
//!   by it.
//!
//! * `AWS::AmazonMQ::Broker`'s properties ARE `CreateBroker`'s own members with the initial
//!   letter lower-cased, all the way down (a `Users` entry's `Username`/`Password`, a
//!   `Logs`' `General`, a `MaintenanceWindowStartTime`'s `DayOfWeek`), so its arm carries
//!   the evaluated document through with the broker's name — the one value CloudFormation
//!   decides — set on the way out and the declared `[{Key, Value}]` tag list sent as the tag
//!   MAP that create takes. Its identity is Amazon MQ's own ("Ref returns the Amazon MQ
//!   broker ID"): `CreateBroker` takes no identifier and answers the `brokerId` it minted
//!   beside the `brokerArn` it built around that id, so the stack reports that id for the
//!   resource and that ARN as its `Arn`, and the delete and the drift read address the
//!   broker by the id.
//!
//! * the three `AWS::Route53Resolver::*` types' properties ARE their creates' own members,
//!   spelled identically on both sides all the way down, so each arm carries the evaluated
//!   document through ([`resolver_request`]) with the one member CloudFormation decides
//!   added: the `CreatorRequestId` every one of those creates requires and no such type
//!   publishes ([`resolver_creator_request_id`]). Each type's identity is Route 53
//!   Resolver's OWN — `Ref` returns the `rslvr-out-…` endpoint id, the `rslvr-rr-…` rule id
//!   and the `rslvr-rrassoc-…` association id, and none of the creates takes an identifier —
//!   so what the stack reports for the resource is the id that create answered with, and an
//!   association is removed by the rule/VPC PAIR its declaration carries rather than by its
//!   own id.
//!
//! * the three `AWS::Route53Resolver::Firewall*` types are the same case with one difference
//!   each: a DNS Firewall domain list's `Domains` are not members of its create at all —
//!   "creates an EMPTY firewall domain list", which `UpdateFirewallDomains` then populates
//!   ([`create_firewall_domain_list`]) — a rule group's `FirewallRules` are each a
//!   `CreateFirewallRule` against the group the first call made
//!   ([`create_firewall_rule_group`]), and an association's properties ARE
//!   `AssociateFirewallRuleGroup`'s own members ([`associate_firewall_rule_group`]). All
//!   three identities are Route 53 Resolver's own (`rslvr-fdl-…`, `rslvr-frg-…`,
//!   `rslvr-frgassoc-…`), and an association is removed by the id that service minted for
//!   it, which is what `DisassociateFirewallRuleGroup` takes.
//!
//! * the five further `AWS::Route53Resolver::*` types are the same case again
//!   ([`create_resolver_query_logging_config`] and its siblings): a query-logging
//!   configuration's properties are
//!   `CreateResolverQueryLogConfig`'s own members and its ASSOCIATION's are
//!   `AssociateResolverQueryLogConfig`'s, an Outpost Resolver's are
//!   `CreateOutpostResolver`'s, and each identity is the id that service minted — an
//!   association being removed by the configuration-and-VPC PAIR its declaration carries. The
//!   two per-VPC BEHAVIOUR configurations are the one difference: a VPC has exactly one
//!   autodefined-reverse setting and one DNSSEC validation setting, which
//!   `UpdateResolverConfig` and `UpdateResolverDnssecConfig` MOVE rather than create, so a
//!   declaration is that move, the read is addressed by the VPC the declaration names, and the
//!   stack's deletion puts the setting back where the service documents it standing without
//!   the resource.
//!
//! * the three `AWS::CodeDeploy::*` types' properties are their creates' own members with the
//!   initial letter lower-cased — EXCEPT the ones whose nested structures CodeDeploy ITSELF
//!   spells in upper camel, its `Tag`, `EC2TagFilter` and `TagFilter` shapes each spelling
//!   `Key`, `Value` and `Type` — so every property of those types carries the rule saying
//!   which of the two it is ([`CodeDeployMember`]), and a property no entry names is REFUSED
//!   rather than dropped. A deployment group's `Deployment` property is no member of its
//!   create at all: it is an application revision deployed as soon as the group exists, so it
//!   is a `CreateDeployment` of its own on the group just created — the same second call a
//!   client makes. An application and a deployment configuration are keyed by their names,
//!   which is what each type's `Ref` returns; a group is keyed by the PAIR of the application
//!   and the group name ([`codedeploy_application_of`]), so its delete and its drift read
//!   carry both.
//!
//! * `AWS::EKS::AccessEntry`'s properties are `CreateAccessEntry`'s own members with a
//!   lower-case initial (`KubernetesGroups`, `PrincipalArn`, `Type`, `Username`), with the
//!   cluster carried in the URI that create binds it to and `Tags` sent as that call's tag
//!   MAP. `AccessPolicies` is no member of that create at all: each entry of it is an
//!   `AssociateAccessPolicy` of its own on the entry just created — the same second call a
//!   client makes — so a policy the declaration lists is associated to the entry rather
//!   than dropped. The entry is keyed by the PAIR of the cluster and the principal ARN
//!   ([`access_entry_identity`]), so its delete and its drift read carry both; an
//!   association Amazon EKS refuses leaves no half-configured entry behind, because the
//!   entry this arm just created is removed before the refusal is reported.
//!
//! * the `AWS::ApiGatewayV2::*` types' properties are their creates' own members with the
//!   initial letter lower-cased, all the way down ([`api_gateway_request`],
//!   [`apigatewayv2_child_request`]), with the declared tags sent as those calls' tag MAP
//!   where the type publishes any. The identity of an api, a mapping, an integration, a
//!   route, a deployment and an authorizer is API Gateway v2's OWN — `Ref` returns the id
//!   each create mints, and none of them takes one — so the stack reports what the create
//!   answered, and an api's `ApiEndpoint` attribute is the endpoint that service really
//!   serves it on. A custom domain name is keyed by the name the template states and a
//!   stage by the stage name it states; a mapping is keyed by the PAIR of its domain and the
//!   minted id ([`apigatewayv2_api_mapping_uri`]) and every resource that lives inside an
//!   api by the pair of that api and its own identifier ([`apigatewayv2_child_uri`]), so
//!   their deletes and drift reads carry both. An api declared with an inline OpenAPI
//!   definition is IMPORTED from it ([`import_apigatewayv2_api`]), which is a different call
//!   on a different binding; one declared with a definition held in Amazon S3 is refused
//!   rather than created without it.
//!
//! * `AWS::ApiGateway::DomainName`'s properties are the REST control plane's own
//!   `CreateDomainName` members under the same rule ([`api_gateway_request`]), with its
//!   `Policy` sent as the TEXT of the document a template declares, since that member is "a
//!   stringified JSON policy document". Its identity is the domain name the template states
//!   ("Ref returns the domain name"), so the create is sent that name and the delete and the
//!   drift read address the domain by it; the endpoint names and the ARN the type publishes
//!   are read off the create's answer ([`APIGATEWAY_DOMAIN_NAME_ATTRIBUTES`]), because only
//!   API Gateway assigns them.
//!
//! * `AWS::SES::ConfigurationSet`'s properties ARE the members of `CreateConfigurationSet` of
//!   the Amazon SES API v2, spelled identically on both sides: each option group the
//!   declaration states (`TrackingOptions`, `DeliveryOptions`, `ReputationOptions`,
//!   `SendingOptions`, `SuppressionOptions`, `VdmOptions`) travels onto that create as the
//!   document it states, beside the name CloudFormation decides and the tags
//!   ([`ses_v2_resources`]). Its identity is CloudFormation's own — "Ref returns the
//!   configuration set name" — so the delete and the drift read address the set by the
//!   resource's physical id.
//!
//! * `AWS::SES::ReceiptRuleSet`'s one property IS the name CloudFormation decides, since
//!   `CreateReceiptRuleSet` takes nothing else ([`create_ses_receipt_rule_set`]), and
//!   `AWS::SES::ReceiptRule`'s three ARE `CreateReceiptRule`'s own members, spelled
//!   identically on both sides (`RuleSetName`, `After`, `Rule`), so the evaluated document
//!   is the request with the one member CloudFormation decides set on the way out: a rule's
//!   `Rule.Name` is REQUIRED by that call, so a declaration that states none has the
//!   resource's own computed name pushed for it ([`create_ses_receipt_rule`]). That name is
//!   what the rule's `Ref` returns, and it is nested inside a property rather than being a
//!   name property of its own, so the arm answers it as the resource's physical id.
//!
//! * `AWS::CodeCommit::Repository`'s properties are `CreateRepository`'s own members with a
//!   lower-case initial (`RepositoryDescription`, `KmsKeyId`), with the repository's name
//!   the one CloudFormation decides and `Tags` sent as that create's tag MAP. `Triggers` is
//!   no member of that create at all: the list it declares IS the repository's trigger
//!   configuration, so it is a `PutRepositoryTriggers` of its own on the repository just
//!   created — the same second call a client makes — and a trigger CodeCommit refuses fails
//!   the resource rather than leaving a repository with no triggers behind. The `Code`
//!   property, which commits a bundle from Amazon S3 into the new repository, is mapped onto
//!   no call here and is REFUSED rather than dropped.
//!
//! * `AWS::Route53::HostedZone`'s properties reach `CreateHostedZone` member by member —
//!   the zone's `Name`, its `HostedZoneConfig`'s comment and the first of the `VPCs` a
//!   private zone answers for, each further one an `AssociateVPCWithHostedZone` of its own —
//!   beside the `CallerReference` every such create requires and the type publishes no
//!   property for ([`route53_caller_reference`]). Its `HostedZoneTags` are no member of
//!   that create at all: a zone is tagged by `ChangeTagsForResource`, in the batches that
//!   call's own bound admits. The zone's identity is Route 53's OWN — "Ref returns the hosted
//!   zone ID", which that create MINTS and no naming rule could compute — so the id it
//!   answered with is what the stack reports for the resource, and that is the value
//!   `GetHostedZone`, `TestDNSAnswer` and a record set's `HostedZoneId` all take.
//!
//! * `AWS::Route53::RecordSet`'s properties ARE the members of the `ResourceRecordSet` a
//!   change batch carries ([`RECORD_SET_MEMBERS`]), spelled identically on both sides, with
//!   one shaped differently — `ResourceRecords` is a list of record VALUES in a template and
//!   a list of `ResourceRecord` structures on the wire — and three that are no members of it:
//!   `HostedZoneId`/`HostedZoneName` say which zone holds the record (the first IS the id,
//!   the second is resolved through `ListHostedZonesByName` as a client resolves it), and
//!   `Comment` is the change batch's own. A record set is created by the `CREATE` action and
//!   removed by the `DELETE` one, which Route 53 matches against the record's own values, so
//!   the delete carries the declaration the create was made from. Its identity is
//!   CloudFormation's ("Ref returns the record name"), so the create answers none of its own.
//!
//! * `AWS::Route53::HealthCheck`'s `HealthCheckConfig` property states the members of the
//!   configuration `CreateHealthCheck` takes ([`HEALTH_CHECK_CONFIG_MEMBERS`]), spelled
//!   identically on both sides, beside the `CallerReference` that create requires and the
//!   type publishes no property for ([`route53_caller_reference`]); its `HealthCheckTags`
//!   reach Route 53 through `ChangeTagsForResource`, as a zone's do. A changed declaration
//!   is applied through `UpdateHealthCheck`, whose members are the editable settings of a
//!   live check, with `ResetElements` for an element the declaration stopped stating. The
//!   check's identity is Route 53's OWN — "Ref returns the health check ID", which that
//!   create MINTS — so the id it answered with is what the stack reports, and that is the
//!   value `GetHealthCheck` and a record set's `HealthCheckId` take.
//!
//! * the three `AWS::Backup::*` types' properties are their creates' own members, with two
//!   differences and no others: a plan's rule list is published as `BackupPlanRule` where
//!   `CreateBackupPlan` takes `Rules`, and a rule's destination vault as
//!   `TargetBackupVault` where it takes `TargetBackupVaultName`
//!   ([`BACKUP_PLAN_MEMBERS`], [`BACKUP_RULE_MEMBERS`]) — so a declared plan body and a
//!   declared selection body reach AWS Backup as the bodies those calls take, and a member
//!   the declaration leaves out is absent from the request, leaving the plan with the
//!   service's own default for it. Each taggable type publishes its tags as a MAP of its
//!   own (`BackupVaultTags`, `BackupPlanTags`), which is the member its create takes them
//!   as ([`backup_declared_tags`]); a selection publishes none. A vault's
//!   `LockConfiguration` is no member of its create at all: it is the
//!   `PutBackupVaultLockConfiguration` a client makes next on the vault just created, and
//!   a lock AWS Backup refuses leaves no unlocked vault behind. A vault is keyed by the
//!   name the template states ("Ref returns the backup vault name"), while a plan's and a
//!   selection's identifiers are AWS Backup's OWN — neither create takes one, and each
//!   answers the id it minted — so what the stack reports for one is that id, which is
//!   what `GetBackupPlan`, `ListBackupSelections` and `GetBackupSelection` resolve; a
//!   selection is addressed by the PAIR of its plan and that id
//!   ([`backup_selection_uri`]), so its delete and its drift read carry both.
//!
//! ## The tags every created resource carries
//!
//! Beside what its declaration asks for, a resource CloudFormation creates carries the tags
//! CloudFormation gives it: the stack-level `Tags` plus `aws:cloudformation:stack-name`,
//! `aws:cloudformation:stack-id` and `aws:cloudformation:logical-id`
//! ([`super::provisioning::StackProvenance`]). That SET is the same for every type, so it is
//! computed once there; APPLYING it is per type, because each owning API takes a tag set its
//! own way — a `Tags` member of the create whose `Tag` shape spells `Key`/`Value` (Amazon
//! SNS, Amazon Data Firehose, Amazon ECR Public, Amazon CloudWatch, Amazon EMR, Amazon
//! SageMaker, IAM), the
//! same list spelled `key`/`value`
//! (Amazon ECS, CodePipeline), a map of key to value (Amazon SQS, AWS FIS), or a tagging
//! call of its own where the create takes no tags at all (Amazon S3's `PutBucketTagging`).
//! [`tags_of`] is the one place the declared and the propagated halves are merged, and a key
//! the declaration itself states keeps the declaration's value. A type that is not taggable
//! — `AWS::WAFRegional::IPSet`, which publishes no `Tags` property — is tagged with nothing,
//! because CloudFormation propagates no tags to one, and a type whose owning API refuses the
//! reserved `aws:` namespace on the path this provisioning call is made over carries the
//! stack's own tags without the three ([`Provisioner::applicable_tags`]).
//!
//! No arm invents a value: a property the template does not declare is absent from the
//! request, and what the owning service answers is what the stack records. A property that
//! is no member of the create's request at all is the PROVIDER's own work where this
//! provisioner does that work — the ACM certificate arm's
//! `DomainValidationOptions.HostedZoneId` names the Route 53 zone CloudFormation itself
//! publishes the certificate's validation record in
//! ([`certificate_validation_records`]) — and is REFUSED rather than dropped where nothing
//! acts on it, so a stack never reports a resource configured differently from its
//! declaration: the FIS arm's `ExperimentReportConfiguration` is the one such property
//! today. Inside a nested structure the member tables are the type's published members, so
//! a member not in one is not a member of the type.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

// The modules and free items of `crate::state` that the per-type arms of this module reach
// by their `super::` path. The arms live in this module's own files
// ([`data_and_storage`] and the ones beside it), so `super::` resolves HERE rather than in
// `crate::state`: re-exporting the names under this module is what keeps one path spelling
// for them across every file of the provisioner, rather than each file importing its own.
// Some are reached only by those files' doc links, which is why the unused-import lint is
// allowed here: dropping them would leave those links pointing at nothing.
#[allow(unused_imports)]
pub(super) use super::{
    drift, dynamic_references, provisioning, scalar_text, service_role, template, DEFAULT_REGION,
};

use super::provisioning::{
    call_json_rpc, call_json_rpc_named, call_query, call_query_as, call_query_compatible_json_rpc,
    call_query_compatible_json_rpc_named,
    call_rest_json,
    call_rest_json_named, call_rest_xml_named,
    invalid_request_exception,
    modelled_declaration, percent_encoded, published_instant, xml_element, xml_elements,
    xml_entry_map, xml_entry_structures, xml_leaf, xml_member_structures, xml_scalar_children,
    xml_scalar_children_of_each,
    Created, ModelledScalar, Readiness,
    Refusal, Removal,
    AWS_JSON_1_0, AWS_JSON_1_1,
};
use super::template::{
    ACMPCA_CERTIFICATE, ACMPCA_CERTIFICATE_AUTHORITY, ACMPCA_CERTIFICATE_AUTHORITY_ACTIVATION,
    ACMPCA_PERMISSION,
    ACM_ACME_ENDPOINT, ACM_CERTIFICATE, AIOPS_INVESTIGATION_GROUP,
    AMPLIFYUIBUILDER_COMPONENT, AMPLIFYUIBUILDER_FORM,
    AMPLIFYUIBUILDER_THEME, AMPLIFY_APP, AMPLIFY_BRANCH, AOSS_COLLECTION,
    AOSS_SECURITY_POLICY, AOSS_VPC_ENDPOINT, APIGATEWAY_BASE_PATH_MAPPING, APIGATEWAY_DOMAIN_NAME, APIGATEWAYV2_API,
    APIGATEWAYV2_API_MAPPING, APIGATEWAYV2_AUTHORIZER, APIGATEWAYV2_DEPLOYMENT,
    APIGATEWAYV2_DOMAIN_NAME, APIGATEWAYV2_INTEGRATION, APIGATEWAYV2_INTEGRATION_RESPONSE,
    APIGATEWAYV2_MODEL, APIGATEWAYV2_ROUTE, APIGATEWAYV2_ROUTE_RESPONSE,
    APIGATEWAYV2_ROUTING_RULE,
    APIGATEWAYV2_VPC_LINK,
    APIGATEWAYV2_STAGE, APPLICATION_INSIGHTS_APPLICATION, APPLICATION_INSIGHTS_APPLICATION_PATH,
    APPLICATION_SIGNALS_GROUPING_CONFIGURATION,
    APPLICATION_SIGNALS_INSTRUMENTATION_CONFIG, APPLICATION_SIGNALS_SERVICE_LEVEL_OBJECTIVE,
    BACKUP_GATEWAY_HYPERVISOR, BACKUP_PLAN, BACKUP_SELECTION, BACKUP_VAULT,
    BATCH_COMPUTE_ENVIRONMENT,
    BATCH_JOB_DEFINITION, BATCH_JOB_QUEUE, BATCH_SERVICE_ENVIRONMENT, BCM_DASHBOARD,
    BATCH_QUOTA_SHARE, BATCH_SCHEDULING_POLICY, BATCH_CONSUMABLE_RESOURCE,
    BCM_SCHEDULED_REPORT, BEDROCK_DATA_SOURCE,
    BEDROCK_FLOW,
    BEDROCK_GUARDRAIL,
    BEDROCK_KNOWLEDGE_BASE,
    BEDROCK_RETRIEVAL_INSTRUCTION,
    BEDROCK_SESSION,
    BEDROCK_APPLICATION_INFERENCE_PROFILE,
    BRAKET_SPENDING_LIMIT, CLEANROOMSML_TRAINING_DATASET,
    GAMELIFT_BUILD, GAMELIFT_SCRIPT,
    VPCLATTICE_ACCESS_LOG_SUBSCRIPTION, VPCLATTICE_SERVICE_NETWORK,
    CLOUDHSM_CLUSTER,
    CLOUDWATCH_DASHBOARD,
    CLOUDWATCH_METRIC_STREAM, CODEARTIFACT_DOMAIN, CODEARTIFACT_REPOSITORY,
    CODEBUILD_PROJECT,
    CODEBUILD_REPORT_GROUP, CODECOMMIT_REPOSITORY, CODEDEPLOY_APPLICATION,
    CODEDEPLOY_DEPLOYMENT_CONFIG, CODEDEPLOY_DEPLOYMENT_GROUP,
    CODEPIPELINE_ACTION_TYPE_IDENTITY, CODEPIPELINE_CUSTOM_ACTION_TYPE, CODEPIPELINE_PIPELINE,
    CODEPIPELINE_WEBHOOK,
    DETECTIVE_GRAPH,
    CODEGURUPROFILER_PROFILING_GROUP,
    CHATBOT_CUSTOM_ACTION,
    SUPPORTAUTHZ_SUPPORT_PERMIT,
    DIRECT_CONNECT_GATEWAY, DIRECT_CONNECT_RESILIENCY_GROUP,
    AUTOSCALING_GROUP, CUSTOMER_PROFILES_DOMAIN,
    COGNITO_USER_POOL_GROUP, DEFAULT_SCHEDULE_GROUP, DLM_LIFECYCLE_POLICY, EC2_LAUNCH_TEMPLATE, EC2_SECURITY_GROUP,
    EC2_SUBNET,
    EC2_VOLUME, EC2_VPC,
    ECR_PUBLIC_REPOSITORY, ECR_PULL_TIME_UPDATE_EXCLUSION,
    ECR_REGISTRY_POLICY, ECR_REGISTRY_SCANNING_CONFIGURATION,
    ECR_REPLICATION_CONFIGURATION, ECR_REPOSITORY,
    ECR_SIGNING_CONFIGURATION, ECS_CLUSTER, ECS_SERVICE,
    EKS_ACCESS_ENTRY,
    EKS_ADDON,
    EKS_CLUSTER,
    EKS_NODEGROUP,
    EKS_POD_IDENTITY_ASSOCIATION,
    EMR_CLUSTER, EVENTS_API_DESTINATION, EVENTS_ARCHIVE, EVENTS_CONNECTION, EVENTS_ENDPOINT,
    EVENTS_EVENT_BUS, EVENTS_EVENT_BUS_POLICY, EVENTS_RULE,
    FIREHOSE_DELIVERY_STREAM, FIS_EXPERIMENT_TEMPLATE,
    ELASTIC_BEANSTALK_APPLICATION, ELASTIC_BEANSTALK_APPLICATION_VERSION,
    ELASTIC_BEANSTALK_CONFIGURATION_TEMPLATE,
    ELASTIC_BEANSTALK_ENVIRONMENT, GLUE_CRAWLER, GLUE_DATABASE, GLUE_TABLE,
    GLUE_TABLE_OPTIMIZER, GRAFANA_WORKSPACE,
    GUARDDUTY_DETECTOR, GUARDDUTY_IP_SET,
    HEALTHLAKE_ARN_NAMESPACE, HEALTHLAKE_DATA_TRANSFORMATION_PROFILE,
    HEALTHLAKE_FHIR_DATASTORE, HEALTHLAKE_PROFILE_ARN_PATH,
    IAM_ACCESS_KEY,
    IOT_CORE_DEVICE_ADVISOR_SUITE_DEFINITION,
    IOTSITEWISE_ASSET_MODEL,
    KINESIS_STREAM,
    KINESIS_CHANNEL, KINESIS_RESOURCE_POLICY, KINESIS_STREAM_CONSUMER,
    KINESISVIDEO_SIGNALING_CHANNEL, KINESISVIDEO_STREAM,
    KMS_ALIAS, KMS_KEY,
    LOCATION_API_KEY, LOCATION_GEOFENCE_COLLECTION, LOCATION_MAP, LOCATION_PLACE_INDEX,
    LOCATION_ROUTE_CALCULATOR, LOCATION_TRACKER, LOCATION_TRACKER_CONSUMER,
    LOCATION_TRACKER_CONSUMER_IDENTITY,
    MASTER_USER_SECRET_ARN_ATTRIBUTE,
    MEDIACONVERT_CERTIFICATE_ASSOCIATION,
    MQ_BROKER, MQ_CONFIGURATION, MSK_CLUSTER, MSK_CLUSTER_POLICY, MSK_CONFIGURATION,
    MSK_CONFIGURATION_REVISION_CREATION_TIME, MSK_CONFIGURATION_REVISION_DESCRIPTION,
    MSK_CONFIGURATION_REVISION_NUMBER,
    MSK_SERVERLESS_CLUSTER, MWAA_ENVIRONMENT, NEPTUNE_GRAPH_GRAPH, NEPTUNE_GRAPH_GRAPH_SNAPSHOT,
    DIRECTORY_SERVICE_MICROSOFT_AD, DIRECTORY_SERVICE_SIMPLE_AD,
    NETWORK_SECURITY_MANAGER_POLICY, NETWORK_SECURITY_MANAGER_RULE,
    NETWORK_SECURITY_MANAGER_SCOPE, NETWORK_SECURITY_MANAGER_TEMPLATE,
    OPENSEARCH_DOMAIN, OMICS_RUN_GROUP, PIPES_PIPE, POLLY_LEXICON, POLLY_LEXICON_ARN_PATH,
    RBIN_RULE,
    REDSHIFT_CLUSTER,
    REDSHIFT_CLUSTER_SUBNET_GROUP, RESOURCE_GROUPS_GROUP, ROUTE53RESOLVER_ENDPOINT,
    ROUTE53RESOLVER_FIREWALL_DOMAIN_LIST, ROUTE53RESOLVER_FIREWALL_RULE_GROUP,
    ROUTE53RESOLVER_FIREWALL_RULE_GROUP_ASSOCIATION,
    ROUTE53RESOLVER_CONFIG, ROUTE53RESOLVER_DNSSEC_CONFIG,
    ROUTE53RESOLVER_OUTPOST_RESOLVER, ROUTE53RESOLVER_QUERY_LOGGING_CONFIG,
    ROUTE53RESOLVER_QUERY_LOGGING_CONFIG_ASSOCIATION,
    ROUTE53RESOLVER_RULE,
    ROUTE53RESOLVER_RULE_ASSOCIATION, ROUTE53_HEALTH_CHECK, ROUTE53_HOSTED_ZONE,
    ROUTE53_CIDR_COLLECTION, ROUTE53_DELEGATION_SET, ROUTE53_TRAFFIC_POLICY,
    ROUTE53_RECORD_SET, ROUTE53_RECORD_SET_GROUP,
    S3TABLES_BUCKET_SEGMENT, S3TABLES_NAMESPACE, S3TABLES_NAMESPACE_IDENTITY,
    S3TABLES_NAMESPACE_PROPERTY, S3TABLES_RESOURCE_POLICY_PROPERTY, S3TABLES_TABLE,
    S3TABLES_TABLE_ARN_ATTRIBUTE, S3TABLES_TABLE_SEGMENT,
    S3TABLES_TABLE_BUCKET, S3TABLES_TABLE_BUCKET_ARN_ATTRIBUTE,
    S3TABLES_TABLE_BUCKET_POLICY, S3TABLES_TABLE_POLICY,
    S3TABLES_TABLE_NAME_PROPERTY, S3TABLES_TABLE_VERSION_TOKEN_ATTRIBUTE,
    S3TABLES_TABLE_WAREHOUSE_LOCATION_ATTRIBUTE,
    S3VECTORS_BUCKET_SEGMENT, S3VECTORS_INDEX,
    S3VECTORS_VECTOR_BUCKET, SAGEMAKER_MODEL_PACKAGE_GROUP, SCHEDULER_SCHEDULE,
    SCHEDULER_SCHEDULE_GROUP, SES_CONFIGURATION_SET, SES_EMAIL_IDENTITY, SES_RECEIPT_RULE,
    SES_RECEIPT_RULE_SET,
    SNS_SUBSCRIPTION,
    SNS_TOPIC, SNS_TOPIC_INLINE_POLICY, SNS_TOPIC_POLICY, SQS_QUEUE, SQS_QUEUE_INLINE_POLICY,
    SQS_QUEUE_POLICY,
    SSM_ASSOCIATION, SSM_PARAMETER, SSM_QUICKSETUP_CONFIGURATION_MANAGER,
    STEP_FUNCTIONS_ACTIVITY,
    TRANSFER_SERVER, WAFV2_IP_SET, WAFV2_REGEX_PATTERN_SET, WAFV2_RULE_GROUP, WAFV2_WEB_ACL,
    WAFV2_WEB_ACL_ASSOCIATION, WAF_REGIONAL_IP_SET, XRAY_GROUP, XRAY_RESOURCE_POLICY,
    XRAY_SAMPLING_RULE,
};
pub(super) use super::template::list_attribute_element;
use super::StoredResource;

/// `AWS::S3::Bucket`: "Ref returns the bucket name", so a resource of this type is a
/// bucket of Amazon S3 addressed by its physical resource id.
const S3_BUCKET: &str = "AWS::S3::Bucket";

/// `AWS::IAM::Role`: "Ref returns the role name".
///
/// Named for the rest of this service's state because the catalogue of the type's
/// replacement-only properties reads it
/// ([`super::template::replacement_properties`]): one spelling of the type, so the arm that
/// provisions a role and the catalogue that says which change replaces one cannot disagree.
pub(crate) const IAM_ROLE: &str = "AWS::IAM::Role";

/// `AWS::IAM::InstanceProfile`: "Ref returns the instance profile name" — the handle every
/// IAM call on one takes (`GetInstanceProfile$InstanceProfileName`) and the name an
/// instance's `IamInstanceProfile` references, which is the physical id the naming rules
/// already compute for the type (its `InstanceProfileName` property), so the type needs no
/// entry in [`super::template::identity_is_service_assigned`].
pub(crate) const IAM_INSTANCE_PROFILE: &str = "AWS::IAM::InstanceProfile";

/// `AWS::IAM::User`: "Ref returns the user name", so a resource of this type is an IAM
/// user addressed by its physical resource id.
const IAM_USER: &str = "AWS::IAM::User";

/// `AWS::IAM::ManagedPolicy`: "Ref returns the ARN of the managed policy" — the handle
/// every IAM operation on a managed policy takes — which is why
/// [`super::template::identity_is_service_assigned`] names this type: the ARN carries the
/// account and the path IAM built it from, and it is what a template passes to another
/// resource's `ManagedPolicyArns` or `PermissionsBoundary`.
pub(crate) const IAM_MANAGED_POLICY: &str = "AWS::IAM::ManagedPolicy";

/// `AWS::RDS::DBInstance`: "Ref returns the DBInstanceIdentifier", so a resource of this
/// type is a DB instance of Amazon RDS addressed by its physical resource id.
pub(crate) const RDS_DB_INSTANCE: &str = "AWS::RDS::DBInstance";
/// `AWS::RDS::DBSubnetGroup`: "Ref returns the DBSubnetGroupName" — the group a DB
/// instance's `DBSubnetGroupName` names, which Amazon RDS resolves before it will create
/// an instance in it.
const RDS_DB_SUBNET_GROUP: &str = "AWS::RDS::DBSubnetGroup";

/// `AWS::RDS::DBParameterGroup`: "Ref returns the DB parameter group name" — the group a DB
/// instance's `DBParameterGroupName` names, and the one `DescribeDBParameters` reports the
/// parameters of.
const RDS_DB_PARAMETER_GROUP: &str = "AWS::RDS::DBParameterGroup";

/// `AWS::RDS::DBClusterParameterGroup`: "Ref returns the DB cluster parameter group name" —
/// the cluster-scoped sibling of the type above, which a DB cluster's
/// `DBClusterParameterGroupName` names.
const RDS_DB_CLUSTER_PARAMETER_GROUP: &str = "AWS::RDS::DBClusterParameterGroup";

/// `AWS::RDS::DBProxy`: "Ref returns the DBProxyName" — the identifier every Amazon RDS
/// call on a proxy takes, which is the physical id the naming rules already compute for the
/// type (its own `DBProxyName` property), so the type needs no entry in
/// [`super::template::identity_is_service_assigned`].
const RDS_DB_PROXY: &str = "AWS::RDS::DBProxy";

/// `AWS::RDS::DBProxyTargetGroup`: not a resource Amazon RDS creates on its own account —
/// a proxy comes up with the one target group it has, named `default` — but the
/// REGISTRATION of the databases that group routes to, plus the connection pool settings
/// of the group. Its identity is the `TargetGroupArn` that service minted, which is what
/// this type's `Ref` returns, so [`super::template::identity_is_service_assigned`] names
/// it.
const RDS_DB_PROXY_TARGET_GROUP: &str = "AWS::RDS::DBProxyTargetGroup";

/// `AWS::BedrockAgentCore::WorkloadIdentity`: "Ref returns the name" of the workload
/// identity — the handle every call of the Amazon Bedrock AgentCore control plane on one
/// takes (`GetWorkloadIdentity`, `UpdateWorkloadIdentity` and `DeleteWorkloadIdentity` each
/// address an identity by its `name`) — so a resource of this type is addressed by its
/// physical resource id.
const BEDROCK_AGENTCORE_WORKLOAD_IDENTITY: &str = "AWS::BedrockAgentCore::WorkloadIdentity";

/// `AWS::Glue::Job`: "Ref returns the job name" — the `Name` the declaration states, which
/// is what `CreateJob` creates the job under and what every AWS Glue operation on a job
/// definition (`GetJob`, `UpdateJob`, `StartJobRun`, `DeleteJob`) addresses it by. That is
/// the physical id the naming rules already compute for a type whose published return
/// values `super::template` carries no entry for, so the type needs none there.
const GLUE_JOB: &str = "AWS::Glue::Job";

/// The code a refusal carries where the change a deployment asks for is one this emulator
/// has not written the owning API call for. It is the same code the scaffold's own 501
/// answers under (`smithy.framework#NotImplemented`), and not a code any AWS service
/// answers, so it is never mistaken for one of theirs.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// How a resource provider built on the CloudFormation resource-provider plugin words a
/// refusal it classifies as that plugin's invalid-request failure: the class's own sentence
/// opener, with the owning service's message after it
/// ([`Provisioner::handler_message`]).
///
/// Read by the per-type half of provisioning too, for a provider whose invalid-request
/// exception is raised around the TYPE it manages as well as the message
/// ([`super::provisioning::logs_resources`]), so there is one spelling of that opener.
pub(in crate::state) const INVALID_REQUEST_PROVIDED: &str = "Invalid request provided: ";

/// How the `AWS::ResourceExplorer2::View` provider opens an invalid-request refusal: its own
/// account of what it could not do, with the SDK's exception after it
/// ([`Provisioner::handler_message`]).
const COULD_NOT_CREATE_THE_VIEW: &str = "Could not create the view: ";

/// How a resource provider built on the CloudFormation resource-provider plugin words a
/// refusal it classifies as that plugin's NOT-FOUND failure: the plugin's own sentence, which
/// names the resource that is not there by its CLOUDFORMATION TYPE and by the identifier the
/// handler was given for it, and carries nothing of the owning service's own wording.
///
/// The sentence is the plugin's and therefore uniform across every resource type, so tooling
/// that triages a rolled-back deployment reads "a resource the template named is missing" off
/// any type's event without knowing the service that answered. That is what a provider's own
/// message would not say — a service names the thing in its own terms and no CloudFormation
/// type at all.
///
/// `resource_type` is the type of the resource the refusal is ABOUT, which for a refusal
/// naming a resource the declaration merely REFERENCES is that referenced type rather than
/// the type being deployed, and `identifier` is the identifier the declaration stated for it.
///
/// The wording itself is NOT stated here: it is the one uniform not-found sentence this crate
/// has ([`super::early_validation::not_found`], which the pre-deployment plans report an
/// absent resource with and which holds it once for every API that reports one), exactly as
/// the converse collision sentence is reported through
/// [`network_and_delivery::already_in_use`]. This is only the seam the per-type arms reach it
/// through, beside [`INVALID_REQUEST_PROVIDED`], so a provider that reports a refusal this
/// way and a plan that reports the same absence cannot drift apart.
pub(in crate::state) fn provider_resource_not_found(resource_type: &str, identifier: &str) -> String {
    super::early_validation::not_found(resource_type, identifier)
}

/// How the resource providers of the `AWS::MSK::*` types OPEN the message they report for a
/// refusal of Amazon MSK: the token of the resource request they were answering, in square
/// brackets, before the service's own message
/// ([`Provisioner::handler_message`]).
///
/// Recorded behaviour, read from the `ResourceStatusReason` of a failed resource of each of
/// those types (in the behavioral corpus `simparity-behavioral-aws-v1`, checks
/// `cloudformation__kafka.deploy-cfn-msk-serverless-cluster-rejects-iam-auth-disabled` and
/// `cloudformation__kafka.deploy-msk-configuration-invalid-kafka-version-rejected-and-\
/// rolled-back`, whose reasons read `Resource handler returned message:
/// "[ClientRequestToken: <token>] <the service's sentence> (Service: Kafka, Status Code:
/// 400, Request ID: …) (SDK Attempt Count: …)…"`), where that service's own API answers the
/// sentence alone. The token is the one the event's own `(RequestToken: …)` carries, since
/// it is the same resource request.
const MSK_HANDLER_REQUEST_TOKEN_LABEL: &str = "ClientRequestToken";

/// The services whose resources this emulator creates. One variant per resource type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Provisioner {
    FirehoseDeliveryStream,
    /// `AWS::Kinesis::Stream`: a data stream of Amazon Kinesis Data Streams — a different
    /// service from the Firehose one above — which `CreateStream` creates and
    /// `DeleteStream` deletes.
    KinesisStream,
    /// `AWS::Kinesis::Channel`: a delivery channel of that same service, which `CreateChannel`
    /// creates under the name the stack decided and `DeleteChannel` removes by the `ChannelARN`
    /// that service minted — the ARN this type's `Ref` returns and this resource's physical id
    /// ([`kinesis_resources`]). The create leaves the channel `CREATING`, so its creation is
    /// held open until that service reports it `ACTIVE`.
    KinesisChannel,
    /// `AWS::Kinesis::StreamConsumer`: a consumer registered with a data stream for enhanced
    /// fan-out, which `RegisterStreamConsumer` registers under the name the stack decided and
    /// `DeregisterStreamConsumer` removes by the `ConsumerARN` that service generated — the ARN
    /// this type's `Ref` returns. A consumer "can't read data while in the CREATING … state",
    /// so its creation is held open until that service reports it `ACTIVE`.
    KinesisStreamConsumer,
    /// `AWS::Kinesis::ResourcePolicy`: the resource-based policy `PutResourcePolicy` attaches to
    /// one of that service's streams or consumers and `DeleteResourcePolicy` removes. The one
    /// call is the type's create and its update alike, and the resource IS the attachment, so
    /// its physical id is the ARN of the resource the policy is on.
    KinesisResourcePolicy,
    CloudWatchMetricStream,
    CloudWatchDashboard,
    /// `AWS::CloudWatch::Alarm`: the alarm Amazon CloudWatch's own `PutMetricAlarm` creates
    /// under the name the stack decided — the name this type's `Ref` returns and the handle
    /// every CloudWatch call about an alarm takes — and `DeleteAlarms` removes. That one
    /// call is documented "Creates or updates an alarm", so it is this type's update as
    /// well as its create ([`cloudwatch_alarms`]).
    CloudWatchAlarm,
    /// `AWS::CloudWatch::CompositeAlarm`: the composite alarm Amazon CloudWatch's own
    /// `PutCompositeAlarm` creates under the name the stack decided — the name this type's
    /// `Ref` returns — and `DeleteAlarms` removes. That one call is documented "Creates or
    /// updates a composite alarm", so it is this type's update as well as its create
    /// ([`cloudwatch_composite_alarms`]).
    CloudWatchCompositeAlarm,
    EcrPublicRepository,
    /// `AWS::ECR::Repository`: a repository of the PRIVATE Amazon ECR registry — a
    /// different service from the public one above — which `CreateRepository` creates
    /// under the repository name its declaration states and `DeleteRepository` deletes,
    /// with the resource-based policy and the lifecycle policy its declaration asks for set
    /// on it. Every setting of a repository that registry writes through a call of its own is
    /// also this type's UPDATE, so a changed declaration is applied to the repository the
    /// stack created rather than dropped ([`update_repository`]), and its
    /// tags travel through that registry's own tagging calls ([`Self::retag`]).
    EcrRepository,
    /// `AWS::ECR::PullTimeUpdateExclusion`: ONE entry of that same registry's PULL-TIME-UPDATE
    /// EXCLUSION LIST — the IAM principal Amazon ECR's own `RegisterPullTimeUpdateExclusion`
    /// adds to it and `DeregisterPullTimeUpdateExclusion` takes off again. The resource IS the
    /// principal it excludes — neither call takes an identifier of its own — so the declared
    /// `PrincipalArn` is the physical id the naming rules already compute for the type, and the
    /// record is read back out of the listing that registry answers its exclusions in
    /// ([`ecr_pull_time_update_exclusions`]).
    EcrPullTimeUpdateExclusion,
    /// `AWS::ECR::SigningConfiguration`: the ONE signing configuration that private registry
    /// holds, which `PutSigningConfiguration` is documented to create or update ("Creates or
    /// updates the registry's signing configuration") and `DeleteSigningConfiguration` removes.
    /// The put is therefore this type's create and its update alike, and no call of the three
    /// takes an identifier: the resource is the registry's own configuration, so a deployment
    /// probes the registry before putting one ([`ecr_signing_configurations`]).
    EcrSigningConfiguration,
    /// `AWS::ECR::RegistryScanningConfiguration`: the ONE scanning configuration that private
    /// registry holds, which `PutRegistryScanningConfiguration` is documented to create or update
    /// ("Creates or updates the scanning configuration for your private registry"). That put is
    /// therefore this type's create and its update alike, and it takes no identifier: the resource
    /// is the registry's own configuration. The registry publishes no call that takes one off, so
    /// the removal puts it back to the configuration a registry with none defined reports
    /// ([`ecr_registry_scanning_configurations`]).
    EcrRegistryScanningConfiguration,
    /// `AWS::ECR::RepositoryCreationTemplate`: the standing instruction that configures every
    /// repository that registry creates FOR ITSELF under one namespace prefix — created by
    /// `CreateRepositoryCreationTemplate` under the `Prefix` its declaration states, which is the
    /// type's primary identifier and so its physical id, re-stated by
    /// `UpdateRepositoryCreationTemplate` and removed by `DeleteRepositoryCreationTemplate`
    /// ([`ecr_repository_creation_templates`]).
    EcrRepositoryCreationTemplate,
    /// `AWS::ECR::RegistryPolicy`: the ONE resource-based policy that private registry carries,
    /// which `PutRegistryPolicy` writes — that call being this type's create and its update alike,
    /// a registry holding exactly one — and `DeleteRegistryPolicy` removes. Neither takes an
    /// identifier: the resource is the registry's own policy
    /// ([`ecr_registry_documents`]).
    EcrRegistryPolicy,
    /// `AWS::ECR::ReplicationConfiguration`: the ONE replication configuration that registry
    /// holds, which `PutReplicationConfiguration` writes and `DescribeRegistry` reports. That
    /// registry publishes no call that takes one off, so the removal puts it back to the
    /// configuration holding no rule ([`ecr_registry_documents`]).
    EcrReplicationConfiguration,
    /// `AWS::EC2::VPC`: a VPC of Amazon EC2, whose `vpc-…` identifier that service assigns.
    Ec2Vpc,
    /// `AWS::EC2::Subnet`: a subnet of one of those VPCs, whose `subnet-…` identifier is
    /// EC2's to assign the same way.
    Ec2Subnet,
    /// `AWS::EC2::SecurityGroup`: a security group of one of those VPCs, whose `sg-…`
    /// identifier is EC2's to assign the same way, with the inline rules its declaration
    /// asks for authorized on it.
    Ec2SecurityGroup,
    /// `AWS::EC2::Volume`: an Amazon EBS volume, whose `vol-…` identifier EC2 assigns the
    /// same way. `CreateVolume` answers the volume `creating`, so its creation is held open
    /// until that service reports it `available`.
    Ec2Volume,
    /// `AWS::EC2::LaunchTemplate`: a launch template of Amazon EC2, whose `lt-…` identifier
    /// that service assigns and whose version numbers it keeps —
    /// `CreateLaunchTemplate` creates it under the name the stack decided and
    /// `DeleteLaunchTemplate` deletes it by the id EC2 answered.
    Ec2LaunchTemplate,
    /// `AWS::AutoScaling::AutoScalingGroup`: a group of Amazon EC2 Auto Scaling, which
    /// `CreateAutoScalingGroup` creates under the name the stack decided — the name this
    /// type's `Ref` returns — and `DeleteAutoScalingGroup` deletes by that name, together
    /// with the instances the group launched.
    AutoScalingGroup,
    /// `AWS::AutoScaling::ScalingPolicy`: a scaling policy of such a group, which
    /// `PutScalingPolicy` creates "or updates" under the name the stack decided — the name
    /// this type's physical id is — and `DeletePolicy` removes by that name. The policy's
    /// ARN is the one Amazon EC2 Auto Scaling minted, published through `Fn::GetAtt`
    /// ([`auto_scaling_policies`]).
    AutoScalingScalingPolicy,
    /// `AWS::AutoScaling::LifecycleHook`: a lifecycle hook of such a group, which
    /// `PutLifecycleHook` creates "or updates" under the name the stack decided — the name
    /// this type's physical id is — and `DeleteLifecycleHook` removes by that name beside the
    /// group's ([`auto_scaling_group_children`]).
    AutoScalingLifecycleHook,
    /// `AWS::AutoScaling::ScheduledAction`: a scheduled capacity change of such a group, which
    /// `PutScheduledUpdateGroupAction` creates "or updates" under the name the stack decided
    /// and `DeleteScheduledAction` removes by that name beside the group's.
    AutoScalingScheduledAction,
    /// `AWS::AutoScaling::WarmPool`: the warm pool that sits beside such a group, which
    /// `PutWarmPool` creates "or updates" and `DeleteWarmPool` removes. A group holds at most
    /// one and it carries no name, so every call addresses it by the GROUP alone.
    AutoScalingWarmPool,
    OpenSearchServerlessCollection,
    OpenSearchServerlessSecurityPolicy,
    /// `AWS::OpenSearchServerless::VpcEndpoint`: a managed interface endpoint of OpenSearch
    /// Serverless, which `CreateVpcEndpoint` creates under the name the stack decided and
    /// `DeleteVpcEndpoint` removes by the `vpce-…` id that service minted — the id this
    /// type's `Ref` returns, because it is what every call on an endpoint takes.
    OpenSearchServerlessVpcEndpoint,
    /// `AWS::OpenSearchService::Domain`: a domain of Amazon OpenSearch Service, which is a
    /// different service from the serverless one above — `CreateDomain` creates it and
    /// `DeleteDomain` deletes it.
    OpenSearchServiceDomain,
    S3Bucket,
    /// `AWS::S3::BucketPolicy`: not a resource of Amazon S3's own but the POLICY of the
    /// bucket it names, which `PutBucketPolicy` writes and `DeleteBucketPolicy` removes —
    /// the queue-policy pair's rule ([`Provisioner::SqsQueuePolicy`]) for the service that
    /// holds a policy as a sub-resource of the bucket.
    S3BucketPolicy,
    /// `AWS::S3Tables::TableBucket`: the table bucket Amazon S3 Tables'
    /// `CreateTableBucket` creates under the name the template states and
    /// `DeleteTableBucket` removes. That service keys a table bucket by its own ARN, which
    /// is this type's physical id and what every call on one takes, so the arms address it
    /// by that ARN rather than by the bucket's name.
    S3TablesTableBucket,
    /// `AWS::S3Tables::Namespace`: the namespace Amazon S3 Tables' `CreateNamespace` creates
    /// INSIDE the table bucket the declaration names and `DeleteNamespace` removes from it.
    /// That service addresses one by the bucket's ARN and the namespace's name together,
    /// which is this type's composite physical id and what the arms read the pair off.
    S3TablesNamespace,
    /// `AWS::S3Tables::Table`: the table Amazon S3 Tables' `CreateTable` creates in the
    /// namespace the declaration names, inside the table bucket it names, and `DeleteTable`
    /// removes from it. That service MINTS the table's ARN, which is this type's physical id
    /// and what its reads and its policy calls take, while the bucket, the namespace and the
    /// table's own name are the three labels every call that addresses one by place takes —
    /// so the arms read that triple off the declaration and report the ARN the create
    /// answered.
    S3TablesTable,
    /// `AWS::S3Tables::TableBucketPolicy`: not a resource of Amazon S3 Tables' own but the
    /// resource POLICY of the table bucket it names, which `PutTableBucketPolicy` attaches and
    /// `DeleteTableBucketPolicy` removes — the bucket-policy rule
    /// ([`Provisioner::S3BucketPolicy`]) for the service that keys its buckets by ARN, so the
    /// bucket's ARN is this resource's own identity and what every call of the arm takes.
    S3TablesTableBucketPolicy,
    /// `AWS::S3Tables::TablePolicy`: the same resource policy for one TABLE, which
    /// `PutTablePolicy` attaches and `DeleteTablePolicy` removes. Those calls address the table
    /// by PLACE while the type names it by the ARN Amazon S3 Tables minted, so the arm reads
    /// the place off that service's own record of the table.
    S3TablesTablePolicy,
    S3VectorsVectorBucket,
    S3VectorsIndex,
    EmrCluster,
    /// `AWS::EMR::SecurityConfiguration`: the security configuration Amazon EMR's own
    /// `CreateSecurityConfiguration` stores under the name the template states — "Ref returns
    /// the Name of the security configuration", which is the handle every call on one takes
    /// and what a cluster names it by — and `DeleteSecurityConfiguration` removes
    /// ([`emr_resources`]).
    EmrSecurityConfiguration,
    /// `AWS::EMR::Studio`: the Studio `CreateStudio` creates in Amazon EMR, whose `es-…`
    /// identifier that service mints — "Ref returns the Studio ID" — and `DeleteStudio`
    /// removes by it.
    EmrStudio,
    /// `AWS::EMR::StudioSessionMapping`: the mapping of ONE identity onto such a Studio,
    /// which `CreateStudioSessionMapping` creates and `DeleteStudioSessionMapping` removes.
    /// Amazon EMR mints no identifier for one, addressing it by the Studio, the identity type
    /// and the identity name together, which is this type's composite physical id and what
    /// the arms read the three parts off.
    EmrStudioSessionMapping,
    /// `AWS::EMRServerless::Application`: the application Amazon EMR Serverless'
    /// `CreateApplication` creates, whose `applicationId` that service MINTS — "Ref returns the
    /// application ID" — which `UpdateApplication` changes and `DeleteApplication` removes by
    /// ([`emr_serverless_applications`]).
    EmrServerlessApplication,
    /// `AWS::EMRContainers::VirtualCluster`: the virtual cluster Amazon EMR on EKS'
    /// `CreateVirtualCluster` registers against the container cluster the declaration names,
    /// whose `id` that service MINTS — "Ref returns the ID of the virtual cluster" — and
    /// `DeleteVirtualCluster` tears down by ([`emr_containers_virtual_clusters`]).
    EmrContainersVirtualCluster,
    /// `AWS::EMRContainers::JobTemplate`: the job template Amazon EMR on EKS'
    /// `CreateJobTemplate` stores the `StartJobRun` values of, whose `arn` that service BUILDS
    /// around the `id` it minted — the ARN being what this type's `Ref` returns — and
    /// `DeleteJobTemplate` removes by that id ([`emr_containers_estate`]).
    EmrContainersJobTemplate,
    /// `AWS::EMRContainers::SecurityConfiguration`: the security configuration that same
    /// service's `CreateSecurityConfiguration` stores the in-transit encryption and Lake
    /// Formation settings of, identified the same way and removed by
    /// `DeleteSecurityConfiguration` ([`emr_containers_estate`]).
    EmrContainersSecurityConfiguration,
    IamRole,
    /// `AWS::IAM::InstanceProfile`: the container that lets an Amazon EC2 instance assume
    /// the role it holds. `CreateInstanceProfile` creates it and
    /// `AddRoleToInstanceProfile` puts the declared role in it.
    IamInstanceProfile,
    IamUser,
    /// `AWS::IAM::AccessKey`: the long-term credential of one of those users, which
    /// `CreateAccessKey` mints and `DeleteAccessKey` deletes. Its id and its secret are
    /// IAM's to generate, so both are read off that create's answer.
    IamAccessKey,
    IamManagedPolicy,
    CodePipelinePipeline,
    /// `AWS::CodePipeline::CustomActionType`: the custom action type a job worker of the
    /// account polls for, which `CreateCustomActionType` registers from the declaration's
    /// own members and `DeleteCustomActionType` removes by the triple that identifies it.
    CodePipelineCustomActionType,
    /// `AWS::CodePipeline::Webhook`: the trigger a third party POSTs to in order to start
    /// one pipeline, which `PutWebhook` creates under the name the template states and
    /// `DeleteWebhook` removes by that name — so the webhook a stack reports created is one
    /// `ListWebhooks` reports and a POST to its published URL really starts
    /// ([`codepipeline_webhooks`]).
    CodePipelineWebhook,
    /// `AWS::CodeBuild::ReportGroup`: a report group of AWS CodeBuild, which
    /// `CreateReportGroup` creates under the name the template states and
    /// `DeleteReportGroup` removes by the ARN that service keyed it by.
    CodeBuildReportGroup,
    /// `AWS::CodeBuild::Project`: a build project of that same service, which
    /// `CreateProject` creates under the name the template states and `DeleteProject`
    /// removes by that name — so the project a stack reports created is one every
    /// CodeBuild read and every `StartBuild` resolves.
    CodeBuildProject,
    /// `AWS::CodeBuild::Fleet`: a compute fleet of that same service, which `CreateFleet`
    /// creates under the name the template decided and `DeleteFleet` removes by the ARN
    /// CodeBuild minted for it — so the fleet a stack reports created is one `ListFleets`
    /// reports and `BatchGetFleets` resolves ([`codebuild_fleets`]). "Ref returns the fleet
    /// ARN", which that create answers and which carries the `<name>:<id>` identifier only
    /// CodeBuild produces.
    CodeBuildFleet,
    EcsCluster,
    /// `AWS::ECS::Service`: the service Amazon ECS's own `CreateService` creates on the
    /// cluster the declaration names, `UpdateService` changes and `DeleteService` removes.
    /// "Ref returns the Amazon Resource Name (ARN)" of the service, which that create
    /// answers and every call about the service takes ([`ecs_services`]).
    EcsService,
    /// `AWS::ECS::CapacityProvider`: the capacity provider Amazon ECS's own
    /// `CreateCapacityProvider` creates under the name the template decided and
    /// `DeleteCapacityProvider` removes by that same name. "Ref returns the capacity
    /// provider name", which is the only handle that service takes for one — a
    /// `DescribeCapacityProviders` read, a `PutClusterCapacityProviders` association and a
    /// `capacityProviderStrategy` entry each name a provider by it
    /// ([`ecs_capacity_providers`]).
    EcsCapacityProvider,
    /// `AWS::ECS::ClusterCapacityProviderAssociations`: the capacity-provider configuration OF
    /// one cluster, which Amazon ECS's own `PutClusterCapacityProviders` sets — the call that
    /// "is used to associate a capacity provider with a cluster", without which no
    /// `capacityProviderStrategy` may name one. "Ref returns the cluster name": the resource IS
    /// that cluster's configuration, so its physical id is the cluster
    /// ([`ecs_cluster_capacity_providers`]).
    EcsClusterCapacityProviderAssociations,
    /// `AWS::ECS::TaskSet`: the task set Amazon ECS's own `CreateTaskSet` creates in a service
    /// whose deployment controller is not the ECS scheduler, `UpdateTaskSet` scales and
    /// `DeleteTaskSet` removes. Its identity is the TRIPLE that service addresses one by — the
    /// cluster, the service and the `id` it minted — and `Fn::GetAtt Id` reads that id, which
    /// is the only handle every call on a task set takes ([`ecs_task_sets`]).
    EcsTaskSet,
    /// `AWS::ECS::PrimaryTaskSet`: which of a service's task sets "is the primary task set",
    /// the one serving production traffic, which Amazon ECS's own
    /// `UpdateServicePrimaryTaskSet` decides. There is one per service, so the resource's
    /// identity is the cluster-and-service pair it is the primary task set OF
    /// ([`ecs_task_sets`]).
    EcsPrimaryTaskSet,
    SqsQueue,
    /// `AWS::SQS::QueuePolicy` and `AWS::SQS::QueueInlinePolicy`, which are not resources
    /// of Amazon SQS's own: each is the `Policy` ATTRIBUTE of the queues it names, so both
    /// are deployed through `SetQueueAttributes` and differ only in which property carries
    /// the queue.
    SqsQueuePolicy,
    SageMakerModelPackageGroup,
    /// `AWS::SageMaker::Model`: the inference model `CreateModel` registers under the name
    /// the template decided — the name every SageMaker call on a model takes — and
    /// `DeleteModel` removes.
    SageMakerModel,
    /// `AWS::SageMaker::EndpointConfig`: the production variants `CreateEndpointConfig`
    /// registers under the name the template decided — the name an endpoint's own
    /// `EndpointConfigName` takes — and `DeleteEndpointConfig` removes.
    SageMakerEndpointConfig,
    /// `AWS::SageMaker::Endpoint`: the hosted endpoint `CreateEndpoint` provisions from one of
    /// those configurations. That create answers the endpoint `Creating`, in which it serves
    /// no inference, so the resource's creation is held open until SageMaker reports it
    /// `InService`, and its deletion is finished once that service no longer holds it.
    SageMakerEndpoint,
    /// `AWS::SageMaker::NotebookInstance`: the managed Jupyter instance
    /// `CreateNotebookInstance` launches under that name. That create answers the instance
    /// `Pending`, in which it serves no session, so the resource's creation is held open
    /// until SageMaker reports it `InService`, and its deletion stops the instance before
    /// `DeleteNotebookInstance` can take it away.
    SageMakerNotebookInstance,
    /// `AWS::SageMaker::NotebookInstanceLifecycleConfig`: the `OnCreate`/`OnStart` scripts a
    /// notebook instance's `LifecycleConfigName` names, which
    /// `CreateNotebookInstanceLifecycleConfig` creates and
    /// `DeleteNotebookInstanceLifecycleConfig` removes.
    SageMakerNotebookInstanceLifecycleConfig,
    SnsTopic,
    /// `AWS::SNS::TopicPolicy` and `AWS::SNS::TopicInlinePolicy`, which are not resources
    /// of Amazon SNS's own: each is the `Policy` ATTRIBUTE of the topics it names, so both
    /// are deployed through `SetTopicAttributes` and differ only in which property carries
    /// the topic — the queue-policy pair's rule ([`Provisioner::SqsQueuePolicy`]) for the
    /// other service that holds a policy as an attribute.
    SnsTopicPolicy,
    /// `AWS::SNS::Subscription`: a subscriber of a topic, which is a resource of Amazon
    /// SNS's own — `Subscribe` creates it and `Unsubscribe` deletes it — beside the inline
    /// `Subscription` list an `AWS::SNS::Topic` may declare.
    SnsSubscription,
    FisExperimentTemplate,
    /// `AWS::FIS::TargetAccountConfiguration`: the configuration ONE target account is
    /// included in a multi-account experiment under, which
    /// `CreateTargetAccountConfiguration` adds to the experiment template its declaration
    /// names and `DeleteTargetAccountConfiguration` removes. FIS mints no identifier for one,
    /// every call about one addressing it by the template and the account together, so that
    /// PAIR is the resource's identity ([`fis_target_account_configurations`]).
    FisTargetAccountConfiguration,
    WafRegionalIpSet,
    Wafv2WebAcl,
    Wafv2RuleGroup,
    Wafv2IpSet,
    Wafv2RegexPatternSet,
    /// `AWS::WAFv2::WebACLAssociation`: not an entity of AWS WAF's own but the BINDING that
    /// puts one of its web ACLs in front of a protected resource, which `AssociateWebACL`
    /// makes and `DisassociateWebACL` removes.
    Wafv2WebAclAssociation,
    /// `AWS::WAFv2::LoggingConfiguration`: not an entity of AWS WAF's own either but the record
    /// that starts a web ACL logging into the destinations it names, which
    /// `PutLoggingConfiguration` stores and `DeleteLoggingConfiguration` removes
    /// ([`wafv2_logging`]).
    Wafv2LoggingConfiguration,
    GlueJob,
    /// `AWS::Glue::Trigger`: a trigger of AWS Glue — what STARTS the jobs and crawlers of a
    /// deployment, on a schedule, on a predicate, on an event or on a caller — which
    /// `CreateTrigger` creates under the name the declaration states, `UpdateTrigger`
    /// overwrites the definition of and `DeleteTrigger` deletes.
    GlueTrigger,
    /// `AWS::Glue::Database`: a database of the AWS Glue Data Catalog, which
    /// `CreateDatabase` creates under the name its `DatabaseInput` states and
    /// `DeleteDatabase` deletes.
    GlueDatabase,
    /// `AWS::Glue::Table`: a table IN one of those databases, which `CreateTable` creates
    /// under the name its `TableInput` states and `DeleteTable` deletes — addressed by the
    /// PAIR that service keys a table by, its own name and the database that holds it.
    GlueTable,
    /// `AWS::Glue::Crawler`: a crawler of that same catalog, which `CreateCrawler` creates
    /// under the name the declaration states and `DeleteCrawler` deletes.
    GlueCrawler,
    /// `AWS::Glue::TableOptimizer`: the compaction, retention or orphan-file-deletion
    /// optimizer OF one of those tables, which `CreateTableOptimizer` registers and
    /// `DeleteTableOptimizer` removes — addressed by the four values that service keys an
    /// optimizer by (the catalog, the database, the table and the optimizer's own type),
    /// which the declaration carries and which are this resource's physical id.
    GlueTableOptimizer,
    /// `AWS::Glue::Classifier`: the classifier a crawler of AWS Glue recognises a data format
    /// with, which `CreateClassifier` creates under the name its one classifier definition
    /// states, `UpdateClassifier` overwrites and `DeleteClassifier` deletes
    /// ([`glue_classifiers`]).
    GlueClassifier,
    /// `AWS::Glue::Connection`: the connection a crawler, a job or a session of AWS Glue
    /// reaches a data store through, which `CreateConnection` creates under the name its
    /// `ConnectionInput` states, `UpdateConnection` overwrites and `DeleteConnection` deletes
    /// ([`glue_connections`]).
    GlueConnection,
    /// `AWS::Glue::ConnectionType`: the connector registration `RegisterConnectionType` makes
    /// under the type name the declaration states and `DeleteConnectionType` removes — a
    /// registration no call of that service changes in place ([`glue_connections`]).
    GlueConnectionType,
    /// `AWS::Glue::Partition`: one partition OF a catalog table, which `CreatePartition`
    /// creates and `DeletePartition` removes — addressed by the four values that service keys
    /// a partition by (the catalog, the database, the table and the partition's own values),
    /// which the declaration carries and which are this resource's physical id
    /// ([`glue_partitions`]).
    GluePartition,
    /// `AWS::Glue::Registry`: a registry of the AWS Glue schema registry, which
    /// `CreateRegistry` creates under the name the declaration states and `DeleteRegistry`
    /// deletes. That service mints the ARN the type's `Ref` returns ([`glue_schema_registry`]).
    GlueRegistry,
    /// `AWS::Glue::Schema`: a schema set IN one of those registries, which `CreateSchema`
    /// creates — refusing a name the registry already holds — `UpdateSchema` changes and
    /// `DeleteSchema` deletes. That service mints the schema's ARN.
    GlueSchema,
    /// `AWS::Glue::SchemaVersion`: one version registered against such a set, which
    /// `RegisterSchemaVersion` registers and `DeleteSchemaVersions` removes. That service mints
    /// the `SchemaVersionId` the type's `Ref` returns.
    GlueSchemaVersion,
    /// `AWS::Glue::SchemaVersionMetadata`: one metadata pair ON such a version, which
    /// `PutSchemaVersionMetadata` stores and `RemoveSchemaVersionMetadata` removes — addressed
    /// by the version, the key and the value together, which are this resource's identity.
    GlueSchemaVersionMetadata,
    /// `AWS::Glue::DataCatalogEncryptionSettings`: the ONE encryption configuration of a Data
    /// Catalog, which `PutDataCatalogEncryptionSettings` REPLACES and
    /// `GetDataCatalogEncryptionSettings` reports — no entity of AWS Glue's own, so what
    /// identifies it is the catalog it is on ([`glue_catalog_encryption`]).
    GlueDataCatalogEncryptionSettings,
    /// `AWS::Glue::UserDefinedFunction`: a Hive-compatible function IN one of the catalog's
    /// databases, which `CreateUserDefinedFunction` creates under the `FunctionName` its
    /// `FunctionInput` states, `UpdateUserDefinedFunction` overwrites and
    /// `DeleteUserDefinedFunction` deletes ([`glue_user_defined_functions`]).
    GlueUserDefinedFunction,
    /// `AWS::Glue::DataQualityRuleset`: the rules an evaluation run of AWS Glue data quality
    /// checks a table against, which `CreateDataQualityRuleset` creates under the name the
    /// declaration states, `UpdateDataQualityRuleset` changes and `DeleteDataQualityRuleset`
    /// deletes ([`glue_data_quality`]).
    GlueDataQualityRuleset,
    /// `AWS::Glue::CustomEntityType`: the pattern sensitive-data detection recognises an entity
    /// by, which `CreateCustomEntityType` creates under the name the declaration states and
    /// `DeleteCustomEntityType` deletes — no call of that service changes one in place.
    GlueCustomEntityType,
    /// `AWS::Glue::IntegrationResourceProperty`: the source and target processing properties OF
    /// one integration resource, which `CreateIntegrationResourceProperty` stores,
    /// `UpdateIntegrationResourceProperty` replaces and `DeleteIntegrationResourceProperty`
    /// removes — no entity of AWS Glue's own, so what identifies it is the resource's ARN
    /// ([`glue_integration_properties`]).
    GlueIntegrationResourceProperty,
    /// `AWS::Glue::Workflow`: the workflow the triggers of a Glue deployment belong to, which
    /// `CreateWorkflow` creates under the name the declaration states, `UpdateWorkflow` changes
    /// and `DeleteWorkflow` deletes ([`glue_workflows`]).
    GlueWorkflow,
    /// `AWS::Glue::SecurityConfiguration`: the encryption settings the jobs and crawlers that
    /// name it run under, which `CreateSecurityConfiguration` creates under the name the
    /// declaration states and `DeleteSecurityConfiguration` deletes — no call of that service
    /// changes one in place.
    GlueSecurityConfiguration,
    GrafanaWorkspace,
    GuardDutyDetector,
    /// `AWS::GuardDuty::IPSet`: a trusted IP list of one of those detectors, which
    /// `CreateIPSet` creates in the detector its declaration names and `DeleteIPSet`
    /// deletes. GuardDuty mints the `IpSetId` that type's `Ref` returns.
    GuardDutyIpSet,
    KmsKey,
    KmsAlias,
    MskCluster,
    MskServerlessCluster,
    /// `AWS::MSK::Configuration`: the `server.properties` document a cluster of either kind
    /// can be given, which `CreateConfiguration` creates under the name the declaration
    /// states and `DeleteConfiguration` deletes — addressed by the `Arn` Amazon MSK minted,
    /// which is what this type's `Ref` returns. That create is also what ADMITS the Apache
    /// Kafka versions the declaration names, so a template naming one that service does not
    /// offer fails the resource instead of reporting a configuration no cluster could be
    /// given.
    MskConfiguration,
    /// `AWS::MSK::ClusterPolicy`: the resource-based policy a cluster of that service carries,
    /// which `PutClusterPolicy` attaches to the cluster its declaration names and
    /// `DeleteClusterPolicy` takes off again. The resource IS the attachment, so its identity is
    /// that cluster's ARN — which the declaration itself states — the put is its create and its
    /// update alike, and what it publishes is the VERSION Amazon MSK stored the document at.
    MskClusterPolicy,
    MqBroker,
    /// `AWS::AmazonMQ::Configuration`: the engine configuration document a broker of that
    /// service can be given, which `CreateConfiguration` creates under the name the
    /// declaration states and `DeleteConfiguration` removes — addressed by the `Id` Amazon MQ
    /// minted, which is what this type's `Ref` returns. The declared `Data` reaches it as the
    /// revision `UpdateConfiguration` adds, that create taking no document at all, and that
    /// service's own reading of the document is what ADMITS it: a declaration it cannot read
    /// fails the resource instead of reporting a configuration no broker could be given.
    MqConfiguration,
    RdsDbInstance,
    /// `AWS::RDS::DBCluster`: a DB cluster of Amazon RDS, which `CreateDBCluster` creates
    /// under the identifier the stack decided — the identifier this type's `Ref` returns —
    /// and `DeleteDBCluster` deletes by it. The create answers the cluster `creating`, in
    /// which it serves no connection, so the resource's creation is held open until Amazon
    /// RDS reports it `available`; a member `AWS::RDS::DBInstance` of the same stack
    /// resolves its `DBClusterIdentifier` against that service's own clusters, which is why
    /// this type has to be created there for real.
    RdsDbCluster,
    /// `AWS::ElastiCache::CacheCluster`: a cache cluster of Amazon ElastiCache, which
    /// `CreateCacheCluster` creates under the `ClusterName` the declaration states — the name
    /// this type's `Ref` returns — and `DeleteCacheCluster` deletes by it. That create
    /// answers the cluster `creating`, in which it serves nothing and carries no endpoint, so
    /// the resource's creation is held open until ElastiCache reports it `available`.
    ElastiCacheCacheCluster,
    /// `AWS::ElastiCache::ServerlessCache`: a serverless cache of Amazon ElastiCache, which
    /// `CreateServerlessCache` creates under the `ServerlessCacheName` the declaration states
    /// — the name this type's `Ref` returns — and `DeleteServerlessCache` deletes by it. That
    /// create answers the cache `creating`, in which it serves nothing and carries no
    /// endpoint, so the resource's creation is held open until ElastiCache reports it
    /// `available`. Creating it there is also what applies that operation's own validation to
    /// the declaration — the subnets held against the ones Amazon EC2 has, the major engine
    /// versions the declared engine offers, the usage-limit bounds — so a template that
    /// service refuses fails the resource rather than being reported created.
    ElastiCacheServerlessCache,
    /// `AWS::ElastiCache::ReplicationGroup`: a replication group of Amazon ElastiCache, which
    /// `CreateReplicationGroup` creates under the `ReplicationGroupId` the declaration states
    /// — the identifier this type's `Ref` returns — and `DeleteReplicationGroup` deletes by
    /// it. That create answers the group `creating`, in which it serves nothing and publishes
    /// no endpoint, so the resource's creation is held open until ElastiCache reports it
    /// `available`. Creating it there is also what applies that operation's own validation to
    /// the declaration — the subnet group resolved against the ones that service holds, the
    /// security groups against Amazon EC2's, the auth token's own form — so a template that
    /// service refuses fails the resource rather than being reported created.
    ElastiCacheReplicationGroup,
    /// `AWS::ElastiCache::SubnetGroup`: the cache subnet group a cluster or a replication
    /// group of Amazon ElastiCache is placed in, which `CreateCacheSubnetGroup` creates under
    /// the name the stack decided — the name this type's `Ref` returns — and
    /// `DeleteCacheSubnetGroup` deletes by it. That service resolves a cache's
    /// `CacheSubnetGroupName` against the groups it HOLDS before it will create one in it
    /// (`CacheSubnetGroupNotFoundFault`), so a stack declaring both has to create this one
    /// there for real.
    ElastiCacheSubnetGroup,
    RdsDbSubnetGroup,
    /// `AWS::DocDB::DBCluster`: a cluster of Amazon DocumentDB, which `CreateDBCluster`
    /// creates under the identifier the stack decided — the identifier this type's `Ref`
    /// returns — and `DeleteDBCluster` deletes by it. Both calls are the relational front
    /// door's, which serves that control plane too ([`docdb_resources`]). The create answers
    /// the cluster `creating`, in which it serves no connection, so the resource's creation
    /// is held open until that service reports it `available`; a member
    /// `AWS::DocDB::DBInstance` of the same stack resolves its `DBClusterIdentifier` against
    /// that service's own clusters, and a client reading the cluster's endpoint out of a
    /// stack output CONNECTS to it, which is why this type has to be created there for real.
    DocdbDbCluster,
    /// `AWS::DocDB::DBInstance`: a member instance of such a cluster, created by
    /// `CreateDBInstance` in the cluster its declaration names and deleted by
    /// `DeleteDBInstance`. Its create answers the instance `creating`, in which it serves no
    /// connection and publishes no endpoint, so the resource's creation is held open until
    /// that service reports it `available`.
    DocdbDbInstance,
    /// `AWS::DocDB::DBSubnetGroup`: the subnet group such a cluster is launched into, whose
    /// declaration is the same document `AWS::RDS::DBSubnetGroup`'s is against the same call,
    /// so it is registered against that type's arm ([`docdb_resources`]).
    DocdbDbSubnetGroup,
    /// `AWS::DocDB::DBClusterParameterGroup`: the cluster parameter group a cluster's
    /// `DBClusterParameterGroupName` names, created and deleted by the same front door's
    /// parameter-group calls ([`docdb_resources::DOCDB_DB_CLUSTER_PARAMETER_GROUP_CALLS`]).
    DocdbDbClusterParameterGroup,
    /// `AWS::DocDB::EventSubscription`: the event notification subscription that publishes this
    /// control plane's events to an Amazon SNS topic, whose declaration is the same document
    /// `AWS::RDS::EventSubscription`'s is against the same `CreateEventSubscription` — so it is
    /// created, read and removed through that type's arm
    /// ([`rds_event_subscriptions`]), under this type's own name and SDK service. The topic the
    /// subscription publishes to is resolved by that service against Amazon SNS, and each
    /// declared category against the ones it publishes for the declared source type, so a
    /// declaration it refuses fails the resource rather than publishing a subscription nothing
    /// holds.
    DocdbEventSubscription,
    /// `AWS::DocDB::GlobalCluster`: a global cluster spanning Regions, which
    /// `CreateGlobalCluster` creates under the identifier the declaration states — the
    /// identifier this type's `Ref` returns — `DescribeGlobalClusters` reports and
    /// `DeleteGlobalCluster` deletes. Its declaration is the same document
    /// `AWS::RDS::GlobalCluster`'s is against the same call, so it is created through that
    /// type's arm ([`rds_global_clusters`]); a cluster joins a global cluster by naming it, and
    /// a client's own read of that service reports the one a completed stack declared, so a
    /// stack declaring one has to create it there for real.
    DocdbGlobalCluster,
    /// `AWS::RDS::OptionGroup`: an option group of Amazon RDS, which `CreateOptionGroup`
    /// creates under the name the stack decided — the name this type's `Ref` returns — and
    /// `DeleteOptionGroup` deletes by it. Amazon RDS resolves a DB instance's
    /// `OptionGroupName` against the groups it HOLDS, and a client's own
    /// `DescribeOptionGroups` reports the group a completed stack declared, so a stack
    /// declaring one has to create it there for real.
    RdsOptionGroup,
    RdsDbParameterGroup,
    RdsDbClusterParameterGroup,
    /// `AWS::RDS::DBSnapshot`: a snapshot of a DB instance, which `CreateDBSnapshot` takes
    /// under the identifier the declaration states — the identifier this type's `Ref` returns
    /// — `DescribeDBSnapshots` reports and `DeleteDBSnapshot` deletes. That create answers the
    /// snapshot `creating`, in which it holds no restorable copy, so the resource's creation is
    /// held open until Amazon RDS reports it `available`.
    RdsDbSnapshot,
    /// `AWS::RDS::ClusterSnapshot`: the cluster-scoped sibling, taken by
    /// `CreateDBClusterSnapshot` and reported by `DescribeDBClusterSnapshots`.
    RdsClusterSnapshot,
    /// `AWS::RDS::DBClusterEndpoint`: a CUSTOM endpoint of a DB cluster, which
    /// `CreateDBClusterEndpoint` creates under the identifier the declaration states,
    /// `DescribeDBClusterEndpoints` reports and `DeleteDBClusterEndpoint` deletes. The ADDRESS
    /// it serves on is Amazon RDS's to assign, so the endpoint a stack publishes is the one
    /// that service really holds, and the create answers it `creating` — in which it resolves
    /// to nothing — so the resource's creation is held open until RDS reports it `available`.
    RdsDbClusterEndpoint,
    /// `AWS::RDS::GlobalCluster`: an Aurora global database, which `CreateGlobalCluster`
    /// creates under the identifier the declaration states — the identifier this type's `Ref`
    /// returns — `DescribeGlobalClusters` reports and `DeleteGlobalCluster` deletes. A DB
    /// cluster joins a global database by naming it, and a client's own read of that service
    /// reports the one a completed stack declared, so a stack declaring one has to create it
    /// there for real.
    RdsGlobalCluster,
    /// `AWS::RDS::EventSubscription`: the event notification subscription that publishes Amazon
    /// RDS's events to an Amazon SNS topic, which `CreateEventSubscription` creates under the
    /// `SubscriptionName` the declaration states — the name this type's `Ref` returns —
    /// `DescribeEventSubscriptions` reports and `DeleteEventSubscription` removes
    /// ([`rds_event_subscriptions`]).
    RdsEventSubscription,
    /// `AWS::Neptune::DBCluster`: the graph DB cluster, which `CreateDBCluster` creates under
    /// the identifier the declaration states — the identifier this type's `Ref` returns —
    /// `DescribeDBClusters` reports, `ModifyDBCluster` changes and `DeleteDBCluster` deletes,
    /// on the one relational front door that serves this engine's control plane
    /// ([`neptune_relational`]). So a client's own `DescribeDBClusters` after the stack reports
    /// `CREATE_COMPLETE` answers with the cluster the template declared, and that control
    /// plane's own create-time validation is what refuses a declared engine version it does not
    /// publish.
    ///
    /// The create answers the cluster `creating`, in which it serves no connection and
    /// publishes no endpoint, so the resource's creation is held open until that service
    /// reports it `available` and the endpoints the type publishes are read off it then.
    NeptuneDbCluster,
    /// `AWS::Neptune::DBInstance`: a member instance of such a cluster, which `CreateDBInstance`
    /// creates in the cluster its declaration names — on the same relational front door
    /// ([`neptune_relational`]) — `DescribeDBInstances` reports and `DeleteDBInstance` removes.
    /// Creating it THERE is what joins it to the cluster: that service resolves the
    /// `DBClusterIdentifier` against the clusters it holds and reports the instance in the
    /// cluster's own `DBClusterMembers` from then on, which is how a client discovers the
    /// cluster's writer and its read replicas — so a stack that declares a cluster and its
    /// instances publishes a topology that service really has.
    ///
    /// The create answers the instance `creating`, in which it serves no connection and
    /// publishes no endpoint, so the resource's creation is held open until that service
    /// reports it `available` and the endpoint the type publishes is read off it then.
    NeptuneDbInstance,
    /// `AWS::Neptune::DBParameterGroup` and `AWS::Neptune::DBClusterParameterGroup`: the two
    /// levels of Amazon Neptune parameter group, created, written, read and deleted by the
    /// parameter-group operations of the one relational front door that serves this engine's
    /// control plane ([`neptune_relational`]) — so a client's own
    /// `DescribeDBClusterParameterGroups` after the stack reports `CREATE_COMPLETE` reports
    /// the group the template declared, with the values it declared, and that engine's own
    /// catalogue is what refuses a declared value outside a parameter's published range.
    NeptuneDbParameterGroup,
    NeptuneDbClusterParameterGroup,
    /// `AWS::Neptune::DBSubnetGroup`: the subnet group a Neptune DB cluster is launched into,
    /// whose declaration is the same document `AWS::RDS::DBSubnetGroup` states against the
    /// same `CreateDBSubnetGroup` — so it is created through that arm, under this type's own
    /// name.
    NeptuneDbSubnetGroup,
    /// `AWS::Neptune::GlobalCluster`: a Neptune global database, which `CreateGlobalCluster`
    /// creates under the identifier the declaration states — the identifier this type's `Ref`
    /// returns — `DescribeGlobalClusters` reports and `DeleteGlobalCluster` deletes. A DB
    /// cluster joins a global database by naming it, so a stack declaring one has to create it
    /// for real.
    NeptuneGlobalCluster,
    /// `AWS::Neptune::EventSubscription`: the event notification subscription that publishes
    /// this control plane's events to an Amazon SNS topic, whose declaration is the same
    /// document `AWS::RDS::EventSubscription`'s is against the same `CreateEventSubscription` on
    /// the one front door that serves both — so it is created, read and removed through that
    /// type's arm ([`rds_event_subscriptions`]), under this type's own name and SDK service.
    /// The topic the subscription publishes to is resolved by that service against Amazon SNS,
    /// the `SourceType` against the source types it accepts a subscription on and each declared
    /// category against the ones it publishes for that source type, so a declaration it refuses
    /// fails the resource rather than publishing a subscription nothing holds.
    NeptuneEventSubscription,
    /// `AWS::RDS::DBProxy`: an RDS proxy, which `CreateDBProxy` creates under the name the
    /// template states and `DeleteDBProxy` deletes. The create answers the proxy
    /// `creating`, so its creation is held open until Amazon RDS reports it `available`.
    RdsDbProxy,
    /// `AWS::RDS::DBProxyTargetGroup`: the databases one of those proxies routes to, which
    /// `RegisterDBProxyTargets` registers in the proxy's own target group and
    /// `DeregisterDBProxyTargets` removes, with the connection pool settings the
    /// declaration asks for applied by `ModifyDBProxyTargetGroup`.
    RdsDbProxyTargetGroup,
    RedshiftCluster,
    /// `AWS::Redshift::ClusterSubnetGroup`: the subnet group a provisioned Redshift cluster
    /// is launched into, which `CreateClusterSubnetGroup` creates under the name
    /// CloudFormation generated for the resource and `DeleteClusterSubnetGroup` deletes.
    ///
    /// Amazon Redshift resolves a cluster's `ClusterSubnetGroupName` against the groups it
    /// HOLDS before it will create a cluster in one (`ClusterSubnetGroupNotFoundFault`), so
    /// a stack declaring both has to create this one for real too — exactly the position
    /// `AWS::RDS::DBSubnetGroup` is in ([`Provisioner::RdsDbSubnetGroup`]).
    RedshiftClusterSubnetGroup,
    /// `AWS::Redshift::ClusterParameterGroup`: the parameter group a provisioned Redshift
    /// cluster's `ClusterParameterGroupName` names, which `CreateClusterParameterGroup`
    /// creates under the name the declaration states — the name this type's `Ref` returns —
    /// `ModifyClusterParameterGroup` writes the declared settings of and
    /// `DeleteClusterParameterGroup` deletes.
    ///
    /// Amazon Redshift resolves a cluster's `ClusterParameterGroupName` against the groups it
    /// HOLDS before it will create a cluster configured from one
    /// (`ClusterParameterGroupNotFoundFault`), so a stack declaring both has to create this
    /// one for real too — exactly the position [`Provisioner::RedshiftClusterSubnetGroup`] is
    /// in.
    RedshiftClusterParameterGroup,
    /// `AWS::Redshift::SnapshotCopyGrant`: the grant that permits Amazon Redshift to encrypt
    /// copied snapshots with a Key Management Service key, which `CreateSnapshotCopyGrant`
    /// creates under the name the declaration states — the name this type's `Ref` returns —
    /// `DescribeSnapshotCopyGrants` reports and `DeleteSnapshotCopyGrant` deletes.
    ///
    /// The grant's whole content is the KEY it covers, which Amazon Redshift resolves against
    /// Key Management Service before it holds one, so a declaration naming a key that service
    /// cannot read is that service's own refusal on this resource.
    RedshiftSnapshotCopyGrant,
    /// `AWS::Redshift::EventSubscription`: the event notification subscription that publishes
    /// that service's events to an Amazon SNS topic, which `CreateEventSubscription` creates
    /// under the name the declaration states — the name this type's `Ref` returns —
    /// `DescribeEventSubscriptions` reports, `ModifyEventSubscription` changes and
    /// `DeleteEventSubscription` removes ([`redshift_event_subscriptions`]).
    ///
    /// The topic the subscription publishes to is resolved by Amazon Redshift against Amazon
    /// SNS before it holds one, so a declaration naming an ARN that service holds no topic
    /// under is that service's own refusal on this resource.
    RedshiftEventSubscription,
    /// `AWS::Redshift::SnapshotSchedule`: the "regular interval for creating snapshots of a
    /// cluster" that `CreateSnapshotSchedule` creates under the identifier the declaration
    /// states — the identifier this type's `Ref` returns — `DescribeSnapshotSchedules`
    /// reports, `ModifySnapshotSchedule` changes and `DeleteSnapshotSchedule` removes
    /// ([`redshift_snapshot_schedules`]).
    ///
    /// Each `ScheduleDefinitions` entry is read by Amazon Redshift itself, so a definition
    /// that states no schedule is that service's own refusal on this resource.
    RedshiftSnapshotSchedule,
    /// `AWS::Redshift::UsageLimit`: the limit on one feature of one cluster that
    /// `CreateUsageLimit` creates under an identifier Amazon Redshift MINTS — the identifier
    /// this type's `Ref` returns — `DescribeUsageLimits` reports, `ModifyUsageLimit` changes
    /// and `DeleteUsageLimit` removes ([`redshift_usage_limits`]).
    ///
    /// The cluster the limit is on is resolved by Amazon Redshift before it holds one, so a
    /// declaration naming a cluster that service does not hold is its own refusal on this
    /// resource.
    RedshiftUsageLimit,
    /// `AWS::Redshift::ScheduledAction`: the registration that triggers one Amazon Redshift
    /// API operation on a schedule, which `CreateScheduledAction` creates under the name the
    /// declaration states — the name this type's `Ref` returns — `DescribeScheduledActions`
    /// reports, `ModifyScheduledAction` changes and `DeleteScheduledAction` removes
    /// ([`redshift_scheduled_actions`]).
    ///
    /// The IAM role the action assumes is resolved by Amazon Redshift against IAM before it
    /// holds one, so a declaration naming a role that service cannot assume is its own refusal
    /// on this resource.
    RedshiftScheduledAction,
    /// `AWS::Redshift::Snapshot`: the manual snapshot of a cluster that `CreateClusterSnapshot`
    /// takes under the identifier the declaration states — the identifier this type's `Ref`
    /// returns — `DescribeClusterSnapshots` reports, `ModifyClusterSnapshot` re-dates and
    /// `DeleteClusterSnapshot` removes ([`redshift_cluster_snapshots`]).
    ///
    /// That create answers the snapshot `creating`, in which nothing can be restored from it,
    /// so the resource's creation is held open until Amazon Redshift reports it `available`.
    RedshiftSnapshot,
    EventsRule,
    /// `AWS::Pipes::Pipe`: a pipe of Amazon EventBridge Pipes, which `CreatePipe` creates
    /// under the name the template states, `UpdatePipe` changes and `DeletePipe` deletes.
    /// That create answers the pipe `CREATING`, in which it moves no record, so the
    /// resource's creation is held open until that service reports it resting in the state
    /// its `DesiredState` asked for.
    PipesPipe,
    /// `AWS::Polly::Lexicon`: a pronunciation lexicon of Amazon Polly, which `PutLexicon`
    /// stores under the name the template states — the one handle every lexicon call takes —
    /// and `DeleteLexicon` removes. The type's `Ref` returns the lexicon's ARN, built around
    /// that name, so each call this provisioner makes is addressed by the name inside it
    /// ([`polly_lexicons`]). That one call is documented to OVERWRITE a lexicon of the same
    /// name in the Region, so it is this type's update as well as its create.
    PollyLexicon,
    SsmParameter,
    /// `AWS::ResourceGroups::Group`: a resource group of Resource Groups, which
    /// `CreateGroup` creates under the name the template states — the name this type's `Ref`
    /// returns and the identifier every Resource Groups call on one takes — `UpdateGroup` and
    /// `UpdateGroupQuery` change and `DeleteGroup` removes. The ARN the type publishes is the
    /// one that service mints, under its own hyphenated `arnNamespace`, so it is read off the
    /// create's own answer.
    ResourceGroupsGroup,
    /// `AWS::ApplicationInsights::Application`: an application of Amazon CloudWatch Application
    /// Insights, which `CreateApplication` creates over the resource group the template names —
    /// the group that service resolves in Resource Groups before it holds anything, and the
    /// identifier every call on an application takes — and `DeleteApplication` removes. The
    /// create answers the application `CREATING` while that service onboards the group's
    /// resources, so its creation is held open until it reports the onboarding finished.
    ///
    /// Its identity is the ARN the type's `Ref` returns, which is a total function of the
    /// Region, the account and that group, so the naming rules compute it.
    ApplicationInsightsApplication,
    /// `AWS::SSM::Association`: a State Manager association of AWS Systems Manager, which
    /// `CreateAssociation` creates, `UpdateAssociation` changes and `DeleteAssociation`
    /// removes.
    ///
    /// Its identity is the `AssociationId` that service MINTS: the create takes no identifier
    /// for the association at all — the `Name` a declaration states names the DOCUMENT the
    /// association applies — and every call on one takes that id, which is why
    /// `template::identity_is_service_assigned` names the type and the create replaces the
    /// stand-in the naming rules computed with the id Systems Manager answered.
    SsmAssociation,
    /// `AWS::SSM::MaintenanceWindow`: a maintenance window of AWS Systems Manager, which
    /// `CreateMaintenanceWindow` creates and `DeleteMaintenanceWindow` removes, and
    /// `AWS::SSM::MaintenanceWindowTarget`: one target registered with such a window, which
    /// `RegisterTargetWithMaintenanceWindow` registers and
    /// `DeregisterTargetFromMaintenanceWindow` removes.
    ///
    /// Each one's identity is the id that service MINTS — the `mw-…` `WindowId` and the
    /// target's own UUID — which is why `template::identity_is_service_assigned` names both
    /// types and each create replaces the stand-in the naming rules computed
    /// ([`ssm_maintenance_windows`]).
    SsmMaintenanceWindow,
    SsmMaintenanceWindowTarget,
    /// `AWS::SSM::MaintenanceWindowTask`: one task registered with such a window, which
    /// `RegisterTaskWithMaintenanceWindow` registers, `UpdateMaintenanceWindowTask` changes
    /// and `DeregisterTaskFromMaintenanceWindow` removes. Its identity is the `WindowTaskId`
    /// that service MINTS, for the reason its two siblings' are
    /// ([`ssm_maintenance_windows`]).
    SsmMaintenanceWindowTask,
    /// `AWS::SSM::OpsItem`: an operational work item of AWS Systems Manager OpsCenter, which
    /// `CreateOpsItem` creates, `UpdateOpsItem` changes and `DeleteOpsItem` removes.
    ///
    /// Its identity is the `OpsItemArn` that service built around the `oi-…` `OpsItemId` it
    /// MINTED — the create takes the issue's own title, description and source and no
    /// identifier at all — which is why `template::identity_is_service_assigned` names the type
    /// ([`ssm_ops_items`]).
    SsmOpsItem,
    /// `AWS::SSM::ResourcePolicy`: the resource-based policy a Systems Manager resource
    /// carries, which `PutResourcePolicy` stores and `DeleteResourcePolicy` removes.
    ///
    /// Its identity is the `PolicyId` that service MINTS, and every call that changes or
    /// removes the policy carries the `PolicyHash` of the version in force
    /// ([`ssm_resource_policies`]).
    SsmResourcePolicy,
    /// `AWS::SSM::ServiceSetting`: the account-level setting an `Id` names, whose value
    /// `UpdateServiceSetting` overwrites and `ResetServiceSetting` puts back.
    ///
    /// The setting's identity is the `SettingId` the declaration states — "you can't create a
    /// new `SettingId`, but you can overwrite the default value" — so nothing of that
    /// identifier is Systems Manager's to mint ([`ssm_service_settings`]).
    SsmServiceSetting,
    /// `AWS::ARCZonalShift::ZonalAutoshiftConfiguration`: the practice run configuration and
    /// the zonal autoshift status Amazon Application Recovery Controller holds for ONE managed
    /// resource, put in place by `CreatePracticeRunConfiguration` and
    /// `UpdateZonalAutoshiftConfiguration`, changed by `UpdatePracticeRunConfiguration` and
    /// taken away by `DeletePracticeRunConfiguration`.
    ///
    /// The resource the configuration is FOR is the identity: "the identifier is the Amazon
    /// Resource Name (ARN) for the resource", which every call of that service on one takes,
    /// so nothing of that identifier is ARC's to mint ([`arc_zonal_shift`]).
    ArcZonalShiftZonalAutoshiftConfiguration,
    /// `AWS::ARCZonalShift::AutoshiftObserverNotificationStatus`: the ONE autoshift observer
    /// notification setting an account and Region hold, which
    /// `UpdateAutoshiftObserverNotificationStatus` puts in force and whose delete puts the
    /// un-opted-in value back.
    ///
    /// The call takes no identifier at all, so the resource's identity is the account and the
    /// Region whose setting it is ([`arc_zonal_shift`]).
    ArcZonalShiftAutoshiftObserverNotificationStatus,
    /// `AWS::ARCRegionSwitch::Plan`: the Region switch PLAN Amazon Application Recovery
    /// Controller holds, which `CreatePlan` makes, `UpdatePlan` rewrites and `DeletePlan`
    /// removes.
    ///
    /// Its identity is the ARN that service MINTS: `CreatePlan` takes the plan's `name` and no
    /// identifier at all — the ARN it answers carries that name and a suffix the service drew
    /// — and every later call on a plan takes that ARN, which is why
    /// `template::identity_is_service_assigned` names the type and the create replaces the
    /// stand-in the naming rules computed ([`arc_region_switch_plans`]).
    ArcRegionSwitchPlan,
    /// `AWS::CodeConnections::Connection`: the connection to a third-party source provider AWS
    /// CodeConnections holds, which `CreateConnection` makes and `DeleteConnection` removes.
    /// That service publishes no call that reconfigures one, so every property of the type is
    /// create-only ([`codeconnections_resources`]).
    ///
    /// Its identity is the ARN that service MINTS: the create takes the connection's name and
    /// no identifier at all, and every later call on a connection takes that ARN — which is why
    /// `template::identity_is_service_assigned` names the type and the create replaces the
    /// stand-in the naming rules computed.
    CodeConnectionsConnection,
    /// `AWS::CodeConnections::Host`: the infrastructure one installed provider runs on, which
    /// `CreateHost` makes, `UpdateHost` re-points at another endpoint or VPC and `DeleteHost`
    /// removes ([`codeconnections_resources`]).
    ///
    /// Its identity is the ARN that service mints too, for the same reason.
    CodeConnectionsHost,
    /// `AWS::CodeStarConnections::Connection`: the same connection at the EARLIER endpoint of
    /// that API, which CloudFormation publishes a type of its own for. `CreateConnection` makes
    /// it there and `DeleteConnection` removes it; that endpoint publishes no call that
    /// reconfigures one either, so every property of the type is create-only
    /// ([`codestarconnections_resources`]).
    ///
    /// Its identity is the ARN that endpoint MINTS, for the reason the renamed endpoint's
    /// connection's is.
    CodeStarConnectionsConnection,
    /// `AWS::AutoScalingPlans::ScalingPlan`: the scaling plan AWS Auto Scaling holds, which
    /// `CreateScalingPlan` makes, `UpdateScalingPlan` rewrites and `DeleteScalingPlan` removes.
    ///
    /// The plan's NAME is the handle every call of that service on it takes, and no property of
    /// the type states one, so the naming rules generate it; the resource's IDENTITY is the ARN
    /// built around that name, which is what its `Ref` returns and what its own `ScalingPlanArn`
    /// attribute carries. The VERSION that service assigns is the other half of that handle, so
    /// it is read off the create's own answer and published as the resource's own attribute. A
    /// stack that reports the resource created is one whose plan that service really holds under
    /// that name, with the target tracking scaling policies its instructions asked for installed
    /// ([`autoscaling_plans`]).
    AutoScalingPlansScalingPlan,
    /// `AWS::SSM::Document`: a document of AWS Systems Manager — a command document, a
    /// runbook, a session document — which `CreateDocument` creates under the name the stack
    /// decided, `UpdateDocument` adds a new version to and `DeleteDocument` removes.
    ///
    /// The name is the document's identity: every Systems Manager call on a document takes it
    /// (`GetDocument$Name`, and `StartAutomationExecution$DocumentName` for a runbook), and it
    /// is what this type's `Ref` returns — so the stand-in the naming rules computed IS the
    /// identifier, and a stack that reports the resource created is one whose document that
    /// service really holds under that name ([`ssm_documents`]).
    SsmDocument,
    StepFunctionsActivity,
    SchedulerScheduleGroup,
    SchedulerSchedule,
    CognitoUserPoolGroup,
    /// `AWS::Cognito::LogDeliveryConfiguration`: the logging destinations of ONE user pool,
    /// which `SetLogDeliveryConfiguration` writes and `GetLogDeliveryConfiguration` reports.
    /// The pool it is on IS its identity, there being at most one such configuration per pool
    /// ([`cognito_user_pool_bindings`]).
    CognitoLogDeliveryConfiguration,
    /// `AWS::Cognito::UserPoolRiskConfigurationAttachment`: the threat-protection settings of
    /// one pool or of one of its app clients, which `SetRiskConfiguration` writes and
    /// `DescribeRiskConfiguration` reports — identified by the level the settings are stored
    /// at ([`cognito_user_pool_bindings`]).
    CognitoUserPoolRiskConfigurationAttachment,
    /// `AWS::Cognito::UserPoolUICustomizationAttachment`: the classic hosted-UI branding of one
    /// pool or of one of its app clients, which `SetUICustomization` writes and
    /// `GetUICustomization` serves — identified the same way
    /// ([`cognito_user_pool_bindings`]).
    CognitoUserPoolUICustomizationAttachment,
    /// `AWS::Cognito::UserPoolUserToGroupAttachment`: the membership of one user in one group
    /// of one pool, which `AdminAddUserToGroup` makes and `AdminRemoveUserFromGroup` takes
    /// away. Amazon Cognito mints no identifier for one, so the three values every call on it
    /// names it by are its identity ([`cognito_user_pool_bindings`]).
    CognitoUserPoolUserToGroupAttachment,
    /// `AWS::Cognito::ManagedLoginBranding`: the managed-login style of one app client, whose
    /// `ManagedLoginBrandingId` `CreateManagedLoginBranding` MINTS — so the identity in force
    /// is the pool and that id ([`cognito_user_pool_bindings`]).
    CognitoManagedLoginBranding,
    /// `AWS::Cognito::Terms`: the terms-of-use or privacy-policy documents managed login
    /// presents for one app client, whose `TermsId` `CreateTerms` MINTS — the same position the
    /// branding style is in ([`cognito_user_pool_bindings`]).
    CognitoTerms,
    AcmAcmeEndpoint,
    /// `AWS::CertificateManager::AcmeDomainValidation`: the domain validation
    /// `CreateAcmeDomainValidation` mints under an ACME endpoint, which authorizes that
    /// endpoint to issue certificates for the domain it names once the prevalidation it is
    /// configured with has proved ownership. Its ARN is ACM's to assign,
    /// `UpdateAcmeDomainValidation` writes its prevalidation configuration and
    /// `DeleteAcmeDomainValidation` takes it away; every one of its arms lives in
    /// [`acm_resources`].
    AcmAcmeDomainValidation,
    /// `AWS::CertificateManager::AcmeExternalAccountBinding`: the binding
    /// `CreateAcmeExternalAccountBinding` mints under an ACME endpoint, whose ARN that
    /// service assigns — `DeleteAcmeExternalAccountBinding` takes it away — and whose every
    /// other arm lives in [`acm_resources`].
    AcmAcmeExternalAccountBinding,
    AcmCertificate,
    /// `AWS::ACMPCA::CertificateAuthority`: a private certificate authority of Amazon Web
    /// Services Private CA, whose ARN that service mints — `CreateCertificateAuthority`
    /// creates it and `DeleteCertificateAuthority` deletes it.
    AcmPcaCertificateAuthority,
    /// `AWS::ACMPCA::Certificate`: a certificate one of those CAs ISSUED, which
    /// `IssueCertificate` creates and whose ARN that service mints. Amazon Web Services
    /// Private CA publishes no call that un-issues one, so the type's deployment has
    /// nothing to delete.
    AcmPcaCertificate,
    /// `AWS::ACMPCA::CertificateAuthorityActivation`: not a resource of that service's own
    /// but the ACTIVATION of one of its CAs — `ImportCertificateAuthorityCertificate` puts
    /// the issued certificate into the CA, and `UpdateCertificateAuthority` applies the
    /// status the declaration asks for.
    AcmPcaCertificateAuthorityActivation,
    /// `AWS::ACMPCA::Permission`: not a resource of that service's own either but the GRANT
    /// one of its CAs makes to a service principal — `CreatePermission` makes it and
    /// `DeletePermission` revokes it — identified by the CA-and-principal pair every call of
    /// that service on one is addressed by.
    AcmPcaPermission,
    Route53ResolverEndpoint,
    Route53ResolverRule,
    Route53ResolverRuleAssociation,
    Route53ResolverFirewallDomainList,
    Route53ResolverFirewallRuleGroup,
    Route53ResolverFirewallRuleGroupAssociation,
    /// `AWS::Route53Resolver::ResolverQueryLoggingConfig`: the query-logging configuration
    /// `CreateResolverQueryLogConfig` makes and `DeleteResolverQueryLogConfig` removes.
    Route53ResolverQueryLoggingConfig,
    /// `AWS::Route53Resolver::ResolverQueryLoggingConfigAssociation`: the binding of one VPC
    /// to one such configuration — `AssociateResolverQueryLogConfig` makes it and
    /// `DisassociateResolverQueryLogConfig`, addressed by the configuration-and-VPC PAIR,
    /// takes it away.
    Route53ResolverQueryLoggingConfigAssociation,
    /// `AWS::Route53Resolver::ResolverConfig`: a VPC's autodefined-reverse setting, which
    /// `UpdateResolverConfig` moves and `GetResolverConfig` reports — the VPC has exactly one,
    /// so the resource's removal puts that setting back to the default the member documents.
    Route53ResolverConfig,
    /// `AWS::Route53Resolver::ResolverDNSSECConfig`: a VPC's DNSSEC validation setting, which
    /// `UpdateResolverDnssecConfig` moves and `GetResolverDnssecConfig` reports — the same
    /// per-VPC singleton, whose removal disables the validation the resource turned on.
    Route53ResolverDnssecConfig,
    /// `AWS::Route53Resolver::OutpostResolver`: the Resolver `CreateOutpostResolver` makes on
    /// an Outpost and `DeleteOutpostResolver` removes.
    Route53ResolverOutpostResolver,
    Route53HostedZone,
    Route53RecordSet,
    Route53RecordSetGroup,
    Route53HealthCheck,
    Route53CidrCollection,
    Route53DelegationSet,
    Route53TrafficPolicy,
    ElasticBeanstalkApplication,
    ElasticBeanstalkApplicationVersion,
    /// `AWS::ElasticBeanstalk::ConfigurationTemplate`: the SAVED CONFIGURATION
    /// `CreateConfigurationTemplate` makes on an application and
    /// `DeleteConfigurationTemplate` removes, each addressed by the application-and-template
    /// pair every call of that service on one takes.
    ElasticBeanstalkConfigurationTemplate,
    ElasticBeanstalkEnvironment,
    TransferServer,
    /// The four AWS Transfer Family resources beside the server — the imported
    /// `AWS::Transfer::Certificate`, the `AWS::Transfer::Profile`, the
    /// `AWS::Transfer::Workflow` and the `AWS::Transfer::Connector` — whose arms are
    /// [`transfer_resources`]'s, each created in Transfer Family itself and addressed by
    /// the identifier that service assigned. The variant carries which of the four the
    /// declaration is.
    TransferResource(transfer_resources::Resource),
    CodeDeployApplication,
    CodeDeployDeploymentGroup,
    CodeDeployDeploymentConfig,
    BatchComputeEnvironment,
    BatchJobQueue,
    BatchServiceEnvironment,
    /// `AWS::Batch::SchedulingPolicy`: the scheduling policy `CreateSchedulingPolicy` creates
    /// under the name the template states and `DeleteSchedulingPolicy` removes, whose arms are
    /// [`batch_share_policies`]'s.
    ///
    /// Its identity is the ARN that service answered — the identifier a job queue's
    /// `schedulingPolicyArn` is created against, so a queue of the same stack cannot be
    /// created at all until the policy beside it really exists.
    BatchSchedulingPolicy,
    /// `AWS::Batch::QuotaShare`: the quota share `CreateQuotaShare` creates ON a job queue and
    /// `DeleteQuotaShare` removes, whose arms are [`batch_share_policies`]'s too.
    ///
    /// Its identity is the ARN AWS Batch composed under that queue, which is the only
    /// identifier every call on a share takes.
    BatchQuotaShare,
    /// `AWS::Batch::ConsumableResource`: the consumable resource `CreateConsumableResource`
    /// creates under the name the template states, `UpdateConsumableResource` re-quantifies
    /// and `DeleteConsumableResource` removes, whose arms are
    /// [`batch_consumable_resources`]'s.
    ///
    /// Its identity is the ARN that service holds the resource under — the identifier a job
    /// definition's `consumableResourceList` names it by — so a definition of the same stack
    /// can claim quantity of it only once the resource really exists.
    BatchConsumableResource,
    /// `AWS::Batch::JobDefinition`: the job-definition REVISION `RegisterJobDefinition`
    /// registers and `DeregisterJobDefinition` takes out of `ACTIVE`, whose arms are
    /// [`batch_job_definitions`]'s.
    ///
    /// Its identity is the ARN that service answered — revision and all, which AWS Batch
    /// allocates — so the create replaces the stand-in the naming rules computed
    /// ([`super::template::identity_is_service_assigned`] names the type).
    BatchJobDefinition,
    EksAccessEntry,
    /// `AWS::EKS::Cluster`: the Kubernetes control plane `CreateCluster` creates under the
    /// name the template states and `DeleteCluster` removes. That create is asynchronous,
    /// so the resource's creation is held open until Amazon EKS reports the cluster
    /// `ACTIVE`.
    EksCluster,
    /// `AWS::EKS::Addon`: the Amazon EKS add-on `CreateAddon` installs ON a cluster and
    /// `DeleteAddon` removes. That install is asynchronous, so the resource's creation is
    /// held open until Amazon EKS reports the add-on `ACTIVE`.
    EksAddon,
    /// `AWS::EKS::Nodegroup`: the managed node group `CreateNodegroup` creates on a cluster
    /// and `DeleteNodegroup` removes. That create is asynchronous too, so the resource's
    /// creation is held open until Amazon EKS reports the group `ACTIVE`.
    EksNodegroup,
    /// `AWS::EKS::PodIdentityAssociation`: the IAM role one Kubernetes service account
    /// assumes, which `CreatePodIdentityAssociation` makes and
    /// `DeletePodIdentityAssociation` removes.
    EksPodIdentityAssociation,
    /// `AWS::EKS::IdentityProviderConfig`: the OIDC identity provider a cluster trusts,
    /// which `AssociateIdentityProviderConfig` associates and
    /// `DisassociateIdentityProviderConfig` removes. Both are asynchronous, so the
    /// resource's creation is held open until Amazon EKS reports the configuration `ACTIVE`
    /// and its deletion until that service no longer holds it
    /// ([`eks_identity_provider_config`]).
    EksIdentityProviderConfig,
    /// `AWS::EKS::Capability`: the managed capability `CreateCapability` creates ON a cluster
    /// and `DeleteCapability` removes, whose software Amazon EKS runs for the cluster. That
    /// create is asynchronous, so the resource's creation is held open until that service
    /// reports the capability `ACTIVE` ([`eks_capabilities`]).
    EksCapability,
    /// `AWS::EKS::CertificateAuthority`: the successor cluster certificate authority
    /// `CreateCertificateAuthority` appends and `DeleteCertificateAuthority` takes out of the
    /// cluster's trust bundle. The append is asynchronous too, so the resource's creation is
    /// held open until Amazon EKS has distributed the authority's trust to the cluster's
    /// managed components (same module).
    EksCertificateAuthority,
    /// `AWS::ApiGateway::DomainName`: a custom domain name of the REST control plane, which
    /// `CreateDomainName` creates under the name the template states and
    /// `DeleteDomainName` removes.
    ApiGatewayDomainName,
    /// `AWS::ApiGateway::BasePathMapping`: the base path of a custom domain name that a
    /// stage of a REST API answers on, which `CreateBasePathMapping` creates under that
    /// domain name and `DeleteBasePathMapping` removes.
    ApiGatewayBasePathMapping,
    ApiGatewayV2Api,
    ApiGatewayV2DomainName,
    ApiGatewayV2ApiMapping,
    ApiGatewayV2Integration,
    ApiGatewayV2Route,
    ApiGatewayV2Stage,
    ApiGatewayV2Deployment,
    ApiGatewayV2Authorizer,
    /// `AWS::ApiGatewayV2::IntegrationResponse`, `AWS::ApiGatewayV2::RouteResponse` and
    /// `AWS::ApiGatewayV2::Model`: the three resources that say what a route of an api
    /// REPLIES — the response one integration selects by the status a call produced, the
    /// response that makes a route two-way, and the schema either names — each created in the
    /// collection its parent holds ([`ApiGatewayV2Child`]) and each identified by the id API
    /// Gateway v2 minted for it.
    ApiGatewayV2IntegrationResponse,
    ApiGatewayV2RouteResponse,
    ApiGatewayV2Model,
    /// `AWS::ApiGatewayV2::RoutingRule`: a routing rule of a CUSTOM DOMAIN NAME of the same
    /// control plane, which `CreateRoutingRule` creates on the domain its declaration names,
    /// `PutRoutingRule` changes and `DeleteRoutingRule` removes. That service MINTS the
    /// `routingRuleId` and the `routingRuleArn` the type publishes, so both are read off that
    /// create's own answer and the ARN — the type's primary identifier — is the identity a
    /// `Ref` resolves to ([`apigatewayv2_routing_rules`]).
    ApiGatewayV2RoutingRule,
    /// `AWS::ApiGatewayV2::VpcLink`: the VPC link a PRIVATE integration of an HTTP api reaches
    /// a VPC through, which `CreateVpcLink` creates, `UpdateVpcLink` renames and
    /// `DeleteVpcLink` removes. That service MINTS the `VpcLinkId` the type publishes and
    /// answers the link still coming up, so the id is read off that create's own answer and
    /// the resource's creation is held open until the link is available
    /// ([`apigatewayv2_vpc_links`]).
    ApiGatewayV2VpcLink,
    /// `AWS::ApiGatewayV2::PortalProduct`: the product a published developer portal presents,
    /// which `CreatePortalProduct` creates, `UpdatePortalProduct` changes and
    /// `DeletePortalProduct` removes. That service MINTS the `portalProductId` and the ARN the
    /// type publishes, so both are read off that create's own answer and the id — the type's
    /// primary identifier — is the identity a `Ref` resolves to
    /// ([`apigatewayv2_portal_products`]).
    ApiGatewayV2PortalProduct,
    /// `AWS::ApiGatewayV2::ApiGatewayManagedOverrides`: the overrides a template states for the
    /// stage, route and integration API Gateway MANAGES for an api, each applied through that
    /// resource's own patch. The resource owns nothing of its own, so removing it reverts
    /// nothing ([`apigatewayv2_managed_overrides`]).
    ApiGatewayV2ManagedOverrides,
    CodeCommitRepository,
    /// `AWS::CodeArtifact::Domain`: a CodeArtifact domain, which `CreateDomain` creates
    /// under the name the template states and `DeleteDomain` removes.
    CodeArtifactDomain,
    /// `AWS::CodeArtifact::Repository`: a repository IN such a domain, which
    /// `CreateRepository` creates there and `DeleteRepository` removes — with every external
    /// connection its declaration asks for associated, which is a call of its own.
    CodeArtifactRepository,
    /// `AWS::CodeArtifact::PackageGroup`: a package group of such a domain, which
    /// `CreatePackageGroup` creates under the PATTERN that identifies it, `UpdatePackageGroup`
    /// changes and `DeletePackageGroup` removes — with every origin restriction its
    /// declaration asks for applied, which is a call of its own
    /// ([`codeartifact_package_groups`]). CodeArtifact MINTS the ARN the type publishes, so it
    /// is read off that create's own answer and is the identity a `Ref` resolves to.
    CodeArtifactPackageGroup,
    /// `AWS::SES::EmailIdentity`: an email identity of Amazon SES — the domain or the address
    /// an account sends from — which `CreateEmailIdentity` creates under the text the
    /// template states and `DeleteEmailIdentity` removes, with the attributes the declaration
    /// asks for written on it.
    SesEmailIdentity,
    /// `AWS::SES::ReceiptRuleSet`: a receipt rule set of Amazon SES, which
    /// `CreateReceiptRuleSet` creates empty and `DeleteReceiptRuleSet` deletes.
    SesReceiptRuleSet,
    /// `AWS::SES::ReceiptRule`: one rule OF such a set, which `CreateReceiptRule` adds to
    /// the set its declaration names and `DeleteReceiptRule` removes from it.
    SesReceiptRule,
    BackupVault,
    BackupPlan,
    BackupSelection,
    /// The other five `AWS::Backup::*` types a template may declare — the logically
    /// air-gapped vault, the audit report plan, the restore testing plan and one of its
    /// selections, and the tiering configuration — each created, read, changed and removed
    /// through AWS Backup's own call for it ([`backup_resources`]). Which of the five the
    /// declaration is travels with the variant, the one set of arms serving them all
    /// ([`backup_resources::Resource`]).
    BackupResource(backup_resources::Resource),
    /// `AWS::Backup::LegalHold`: the hold that prevents the deletion of the recovery points it
    /// selects, which `CreateLegalHold` places under the identity AWS Backup mints for it and
    /// `CancelLegalHold` RELEASES when the stack is deleted — that service publishing no delete
    /// for a hold at all ([`backup_legal_holds`]). Everything about a hold but its tags is fixed
    /// when it is created, so a changed declaration of any of it replaces the hold.
    BackupLegalHold,
    /// `AWS::Bedrock::Guardrail`: a guardrail of Amazon Bedrock's own control plane, which
    /// `CreateGuardrail` creates under the name the template states, `UpdateGuardrail`
    /// changes and `DeleteGuardrail` removes. Amazon Bedrock MINTS the `guardrailId` and
    /// the ARN the type publishes, so both are read off that create's own answer and the
    /// ARN is the identity a `Ref` resolves to.
    BedrockGuardrail,
    /// `AWS::Bedrock::KnowledgeBase`: a knowledge base of Amazon Bedrock Agent's build-time
    /// control plane, which `CreateKnowledgeBase` creates under the name the template states,
    /// `UpdateKnowledgeBase` changes and `DeleteKnowledgeBase` removes. That service MINTS
    /// the ten-character `knowledgeBaseId` the type publishes — the handle every
    /// knowledge-base API takes — so it is read off that create's own answer and is the
    /// identity a `Ref` resolves to.
    BedrockKnowledgeBase,
    /// `AWS::Bedrock::DataSource`: the data source attached to one of those knowledge bases,
    /// which `CreateDataSource` creates under the name the template states,
    /// `UpdateDataSource` changes and `DeleteDataSource` removes. That service MINTS the
    /// ten-character `dataSourceId` the type publishes — the handle every data-source and
    /// ingestion API takes beside the knowledge base's own id — so it is read off that
    /// create's own answer, and the identity a `Ref` resolves to is the knowledge base and
    /// that id joined ([`super::template::bedrock_data_source_identity`]).
    BedrockDataSource,
    /// `AWS::Bedrock::Flow`: a FLOW of Amazon Bedrock Agent's build-time control plane, which
    /// `CreateFlow` creates under the name the template states, `UpdateFlow` changes and
    /// `DeleteFlow` removes. That service MINTS the ten-character `id` and the `flow/<id>`
    /// ARN the type publishes — the handles the build-time calls and the runtime `InvokeFlow`
    /// alike address a flow by — so both are read off that create's own answer and the ARN is
    /// the identity a `Ref` resolves to.
    BedrockFlow,
    /// `AWS::Bedrock::Prompt`: a PROMPT of the prompt library of the same control plane, which
    /// `CreatePrompt` creates under the name the template states, `UpdatePrompt` changes and
    /// `DeletePrompt` removes. That service MINTS the ten-character `id` and the `prompt/<id>`
    /// ARN the type publishes — the handles every call on a prompt takes as its
    /// `promptIdentifier` — so both are read off that create's own answer and the ARN is the
    /// identity a `Ref` resolves to ([`bedrock_prompts`]).
    BedrockPrompt,
    /// `AWS::Bedrock::PromptVersion`: the immutable VERSION of such a prompt, which
    /// `CreatePromptVersion` cuts from the prompt's draft and `DeletePrompt` removes by its
    /// number. That service NUMBERS the cut and answers the prompt's ARN with that number after
    /// it, which is the ARN the type publishes and the identity a `Ref` resolves to, so it is
    /// read off that create's own answer. There is no [`Self::update`] arm: that service
    /// publishes no update of a cut version, so every change to one is a replacement
    /// ([`super::template::replacing_properties`]).
    BedrockPromptVersion,
    /// `AWS::Bedrock::RetrievalInstruction`: a RETRIEVAL INSTRUCTION of the same build-time
    /// control plane, which `CreateRetrievalInstruction` stores under the name the template
    /// states, `UpdateRetrievalInstruction` puts a new revision of under review and
    /// `DeleteRetrievalInstruction` removes. That service MINTS the ten-character
    /// `retrievalInstructionId` and the `retrieval-instruction/<id>` ARN the type publishes, so
    /// both are read off that create's own answer and the ARN is the identity a `Ref` resolves
    /// to, every call on the instruction being addressed by the id inside it
    /// ([`bedrock_retrieval_instructions`]). Both the create and the update are ASYNCHRONOUS,
    /// so the resource is held open until that service reports the content review settled.
    BedrockRetrievalInstruction,
    /// `AWS::Bedrock::FlowVersion`: the immutable VERSION of a flow, which `CreateFlowVersion`
    /// cuts from the flow's draft and `DeleteFlowVersion` removes. A version carries no ARN of
    /// its own, and that service NUMBERS the cut, so this resource's identity is the flow and
    /// that number TOGETHER — the two labels every later call on the version binds
    /// ([`super::template::bedrock_flow_version_identity`]) — read off that create's own
    /// answer. It has no [`Self::update`] arm for the same reason a prompt version has none
    /// ([`bedrock_flow_versions`]).
    BedrockFlowVersion,
    /// `AWS::Bedrock::FlowAlias`: the ALIAS that points at one of those flow versions — what the
    /// Bedrock Agent RUNTIME plane's `InvokeFlow` takes as its `flowAliasIdentifier` — which
    /// `CreateFlowAlias` makes, `UpdateFlowAlias` re-points and `DeleteFlowAlias` removes. That
    /// service MINTS the `id` and the `flow/<flowId>/alias/<id>` ARN the type publishes, so both
    /// are read off that create's own answer and the ARN is the identity a `Ref` resolves to.
    BedrockFlowAlias,
    /// `AWS::Bedrock::Session`: a SESSION of the Bedrock Agent RUNTIME plane, which
    /// `CreateSession` mints, `UpdateSession` changes and `DeleteSession` removes. That
    /// service MINTS the `sessionId` (a uuid) and the `session/<uuid>` ARN the type publishes
    /// — the two forms every call on a session takes as its `sessionIdentifier` — so both are
    /// read off that create's own answer and the ARN is the identity a `Ref` resolves to.
    BedrockSession,
    /// `AWS::Bedrock::ApplicationInferenceProfile`: an APPLICATION INFERENCE PROFILE of
    /// Amazon Bedrock's own control plane, which `CreateInferenceProfile` makes over the model
    /// source the template states and `DeleteInferenceProfile` removes — that service
    /// publishing no update of one. It MINTS the `inferenceProfileArn` the type publishes,
    /// whose resource segment carries an `inferenceProfileId` of its own, so both are read off
    /// that create's own answer and its own report of the profile, and the ARN is the identity
    /// a `Ref` resolves to.
    BedrockApplicationInferenceProfile,
    /// One of the six remaining resources of Amazon Bedrock's OWN control plane — the
    /// immutable VERSION an `AWS::Bedrock::GuardrailVersion` cuts, the account-level
    /// configuration an `AWS::Bedrock::EnforcedGuardrailConfiguration` installs, the document
    /// an `AWS::Bedrock::ResourcePolicy` attaches, the policy an
    /// `AWS::Bedrock::AutomatedReasoningPolicy` declares, the version an
    /// `AWS::Bedrock::AutomatedReasoningPolicyVersion` cuts of one, and the router an
    /// `AWS::Bedrock::IntelligentPromptRouter` declares — which `CreateGuardrailVersion`,
    /// `PutEnforcedGuardrailConfiguration`, `PutResourcePolicy`,
    /// `CreateAutomatedReasoningPolicy`, `CreateAutomatedReasoningPolicyVersion` and
    /// `CreatePromptRouter` create there, that service's own puts and `UpdateAutomatedReasoningPolicy`
    /// change, and its deletes remove. Five of the six are addressed by an identity that
    /// service MINTS — a guardrail's id with the number of the cut, a `configId`, a
    /// `policyArn`, that ARN with the number of the cut after it, a `promptRouterArn` — read
    /// off the create's own answer; the sixth, a resource POLICY, is addressed by the ARN of
    /// the resource it is attached to, which its own declaration states. Which of the six it is
    /// travels with the variant, so the one set of arms serves all of them
    /// ([`bedrock_control_plane`]).
    BedrockControlPlaneResource(bedrock_control_plane::Resource),
    /// One of the three resources of Amazon Bedrock DATA AUTOMATION's build-time control
    /// plane — the blueprint an `AWS::Bedrock::Blueprint` declares, the project an
    /// `AWS::Bedrock::DataAutomationProject` declares and the library an
    /// `AWS::Bedrock::DataAutomationLibrary` declares — which that service's own
    /// `CreateBlueprint`, `CreateDataAutomationProject` and `CreateDataAutomationLibrary`
    /// create, its updates change and its deletes remove. Every one of those creates MINTS the
    /// ARN the type publishes — the handle each of that plane's calls on the resource takes —
    /// so it is read off the create's own answer and is the identity a `Ref` resolves to. Which
    /// of the three it is travels with the variant, so the one set of arms serves all three
    /// ([`bedrock_data_automation`]).
    BedrockDataAutomation(bedrock_data_automation::Resource),
    /// `AWS::BedrockAgentCore::WorkloadIdentity`: a workload identity of the Amazon Bedrock
    /// AgentCore control plane, which `CreateWorkloadIdentity` creates under the name the
    /// template states, `UpdateWorkloadIdentity` changes and `DeleteWorkloadIdentity`
    /// removes. The name IS the identity's handle — every call on one takes it — so it is
    /// the physical id the naming rules already compute for the type.
    BedrockAgentCoreWorkloadIdentity,
    /// `AWS::BedrockAgentCore::Runtime`: an agent runtime of the same control plane, which
    /// `CreateAgentRuntime` creates under the name the template states, `UpdateAgentRuntime`
    /// changes — publishing a new `agentRuntimeVersion` for it — and `DeleteAgentRuntime`
    /// removes. That service MINTS the `agentRuntimeId` the type publishes, the handle every
    /// runtime API and the data plane's own invoke take, so it is read off that create's own
    /// answer and is the identity a `Ref` resolves to.
    BedrockAgentCoreRuntime,
    /// `AWS::BedrockAgentCore::Memory`: a memory of the same control plane, which
    /// `CreateMemory` creates under the name the template states and `DeleteMemory` removes.
    /// That service MINTS the `memoryId` the type publishes — the handle `GetMemory` and
    /// every event and record API take — so it is read off that create's own answer.
    ///
    /// The type has no [`Self::update`] arm: `UpdateMemory` takes its `memoryStrategies` as a
    /// MODIFY document (the strategies to add, to change and to delete) rather than as the
    /// list a declaration states, so a changed declaration of this type is reported as NOT
    /// applied rather than as a success that sent a document the template does not describe.
    BedrockAgentCoreMemory,
    /// `AWS::BedrockAgentCore::Gateway`: a gateway of the same control plane, which
    /// `CreateGateway` creates under the name the template states, `UpdateGateway` changes
    /// and `DeleteGateway` removes. That service MINTS the `gatewayId` the type publishes —
    /// the handle every call on a gateway and on its targets takes — so it is read off that
    /// create's own answer.
    BedrockAgentCoreGateway,
    /// `AWS::BedrockAgentCore::GatewayTarget`: one TARGET of such a gateway, which
    /// `CreateGatewayTarget` creates on the gateway the declaration names,
    /// `UpdateGatewayTarget` changes and `DeleteGatewayTarget` removes. That service MINTS
    /// the `targetId` — ten alphanumerics, which no name CloudFormation decides could satisfy
    /// — and every call on a target binds the gateway BESIDE it, so this resource's physical
    /// id is the two joined ([`super::template::agentcore_gateway_target_identity`]).
    BedrockAgentCoreGatewayTarget,
    /// `AWS::BedrockAgentCore::CodeInterpreter` and `AWS::BedrockAgentCore::Browser`: the two
    /// SANDBOX types of the same control plane, which `CreateCodeInterpreter` /
    /// `CreateBrowser` create under the name the template states and the matching deletes
    /// remove. That service MINTS the `codeInterpreterId` / `browserId` the type publishes
    /// and builds the ARN that carries it, so both are read off the create's own answer. Each
    /// value names which of the two it is, so the one set of arms serves both.
    BedrockAgentCoreSandbox(bedrock_agentcore_gateways::Sandbox),
    /// The rest of the Amazon Bedrock AgentCore ESTATE a template declares — the browser
    /// profile, the configuration bundle, the consent portal, the dataset, the evaluator, a
    /// gateway's rate limit and rule, the OAuth2 credential provider, the online evaluation
    /// config, the policy engine and its policies, the resource policy on an AgentCore
    /// resource and a runtime's endpoint — each created in that control plane by its own
    /// `Create…`/`Put…` and removed by its own `Delete…`. Every one of them is addressed by
    /// the identifier that service MINTED, by the NAME it was created under or by the ARN of
    /// the resource the document is attached to, and the ones whose calls bind a parent
    /// resource BESIDE their own identifier are identified by the pair. Each value names
    /// which of the thirteen the declaration is, so the one set of arms serves them all
    /// ([`bedrock_agentcore_estate`]).
    BedrockAgentCoreEstate(bedrock_agentcore_estate::Resource),
    /// `AWS::Braket::SpendingLimit`: a spending limit of Amazon Braket's own control plane,
    /// which `CreateSpendingLimit` makes for the quantum device the template names,
    /// `UpdateSpendingLimit` changes and `DeleteSpendingLimit` removes. That service MINTS
    /// the `spendingLimitArn` the type publishes — the handle every spending-limit API takes
    /// — so it is read off that create's own answer and is the identity a `Ref` resolves to.
    BraketSpendingLimit,
    /// `AWS::SupportAuthZ::SupportPermit`: the authorization AWS Support Authorization records
    /// for a support operator, which `CreateSupportPermit` makes under the name the declaration
    /// states and `DeleteSupportPermit` revokes. That service mints NOTHING: a permit is stored
    /// under its name and addressed by the ARN built around it, so the identity is the one the
    /// naming rules compute and the ARN the create ANSWERED is read back for it
    /// ([`supportauthz_support_permits`]).
    SupportAuthZSupportPermit,
    /// `AWS::DataBrew::*`: the dataset, the recipe, the ruleset, the schedule, the project and
    /// the job of AWS Glue DataBrew, each created by that service's own `Create…` under the
    /// NAME the declaration states, changed by its own `Update…` and removed by its own delete.
    /// That service mints nothing: every resource of it is stored under its name, which is what
    /// each type's `Ref` returns, so the identity is the one the naming rules compute. The one
    /// variant carries which of the six the declaration is
    /// ([`databrew_resources`]).
    DataBrewResource(databrew_resources::Resource),
    /// `AWS::ServerlessRepo::Application`: the application the AWS Serverless Application
    /// Repository publishes, which `CreateApplication` publishes under the name the
    /// declaration states, `UpdateApplication` changes and `DeleteApplication` removes. That
    /// service mints NOTHING: an application is addressed by its `ApplicationId`, the ARN built
    /// around the published name, so the identity is the one the naming rules compute and the
    /// create's own answer is read back for it ([`serverlessrepo_applications`]).
    ServerlessRepoApplication,
    /// `AWS::AgentRegistry::Registry`: the catalog of the Amazon Web Services Agent Registry
    /// control plane that "organizes registry records and defines their discovery
    /// authorization", which `CreateRegistry` makes and `DeleteRegistry` removes. That service
    /// MINTS the `registryArn` the type publishes — one of the two forms every
    /// `RegistryIdentifier` of that service accepts — so it is read off the create's own answer
    /// and is the identity a `Ref` resolves to. Its creation is asynchronous, so the resource is
    /// held open until that service reports the registry `READY`
    /// ([`agent_registry_resources`]).
    AgentRegistryRegistry,
    /// `AWS::AgentRegistry::RegistryRecord`: the record inside such a registry that "describes a
    /// discoverable resource", which `CreateRegistryRecord` makes in the registry the
    /// declaration names and `DeleteRegistryRecord` removes. That service MINTS the `recordArn`
    /// the type publishes, which nests the record's own id under its registry's path, and its
    /// creation is asynchronous the same way.
    AgentRegistryRegistryRecord,
    /// `AWS::DevOpsAgent::AgentSpace`: the control-plane resource of the Amazon Web Services
    /// DevOps Agent service that every resource of it lives inside, which `CreateAgentSpace`
    /// makes and `DeleteAgentSpace` removes. That service MINTS the `agentSpaceId` the type
    /// publishes — the handle every agent-space API takes — so it is read off the create's own
    /// answer and is the identity a `Ref` resolves to ([`devops_agent_resources`]).
    DevOpsAgentAgentSpace,
    /// `AWS::DevOpsAgent::Association`: the association inside one such space that "defin[es]
    /// how the agent interacts with external services", which `AssociateService` makes and
    /// `DisassociateService` removes. The association is a BINDING, so its identity is the pair
    /// every call of that service on one takes — the space and the `associationId` that service
    /// minted — and a configuration naming a role that service will not assume is its own
    /// refusal, which fails the resource.
    DevOpsAgentAssociation,
    /// `AWS::DevOpsAgent::PrivateConnection`: the connection to a target resource that
    /// `CreatePrivateConnection` makes under the NAME the declaration states and
    /// `DeletePrivateConnection` removes. That service mints no identifier for one — every call
    /// addresses a connection by that name — and both its creation and its deletion are
    /// asynchronous, so the resource is held open until that service reports the connection
    /// `ACTIVE` and its removal until that service no longer holds it.
    DevOpsAgentPrivateConnection,
    /// `AWS::APS::Workspace`: the Amazon Managed Service for Prometheus workspace metrics are
    /// ingested into and queried from, which `CreateWorkspace` makes, `UpdateWorkspaceAlias`
    /// renames and `DeleteWorkspace` removes. That service MINTS the `workspaceId` the ARN this
    /// type publishes carries, so the identity is read off the create's own answer, and the
    /// workspace's alert manager definition, its two logging configurations and its workspace
    /// configuration are each written by a call of their own once it is `ACTIVE`
    /// ([`aps_resources`]).
    ApsWorkspace,
    /// `AWS::APS::AnomalyDetector`: the detector that evaluates one Random Cut Forest query
    /// inside such a workspace, which `CreateAnomalyDetector` makes, `PutAnomalyDetector`
    /// changes and `DeleteAnomalyDetector` removes. That service MINTS the `anomalyDetectorId`
    /// the type's ARN carries beside the workspace's own id.
    ApsAnomalyDetector,
    /// `AWS::APS::ResourcePolicy`: the resource-based policy `PutResourcePolicy` attaches to
    /// one such workspace and `DeleteResourcePolicy` removes. The one call is the type's create
    /// and its update alike, and the resource IS the attachment, so its physical id is the ARN
    /// of the workspace the policy is on.
    ApsResourcePolicy,
    /// `AWS::APS::RuleGroupsNamespace`: the namespace of recording and alerting rules
    /// `CreateRuleGroupsNamespace` makes inside such a workspace under the name the declaration
    /// states, which `PutRuleGroupsNamespace` changes and `DeleteRuleGroupsNamespace` removes.
    /// The ARN that service holds it under carries the minted workspace id beside that name, so
    /// the identity is read off the create's own answer.
    ApsRuleGroupsNamespace,
    /// `AWS::Budgets::Budget`: the budget AWS Budgets' own `CreateBudget` makes under the
    /// name the template states, `UpdateBudget` changes and `DeleteBudget` removes — the
    /// name being the one handle every call of that service on a budget takes, so nothing
    /// of the identity is that service's to mint ([`budgets`]).
    BudgetsBudget,
    /// `AWS::Budgets::BudgetsAction`: one ACTION of such a budget, which
    /// `CreateBudgetAction` makes on the budget the declaration names and
    /// `DeleteBudgetAction` removes. That service MINTS the `ActionId` the type publishes,
    /// and every call on an action binds the budget BESIDE it, so this resource's physical
    /// id is the two joined ([`budgets`]).
    BudgetsAction,
    /// `AWS::SMSVOICE::*`: the seven AWS End User Messaging SMS and Voice resources a
    /// template declares, each created by that service's own `Create…`/`Put…` call and
    /// removed by its own `Delete…` ([`sms_voice`]). A configuration set and an opt-out list
    /// are NAMED by the declaration; the other four resources carry the identifier that
    /// service MINTED, read off the create's own answer, and a resource policy is identified
    /// by the ARN of the resource it is attached to. Each value names which of the seven the
    /// declaration is, so the one set of arms serves them all.
    SmsVoiceResource(sms_voice::Resource),
    /// The five `AWS::SES::MailManager*` resources Amazon SES Mail Manager's own control
    /// plane makes: the address list `CreateAddressList` makes, the archive `CreateArchive`
    /// makes, the relay `CreateRelay` makes, the rule set `CreateRuleSet` makes and the
    /// traffic policy `CreateTrafficPolicy` makes, each removed by that service's own
    /// `Delete…`. Every one of the five carries the identifier that service MINTED, read off
    /// the create's own answer, and publishes the ARN that service reports for it. Each value
    /// names which of the five the declaration is, so the one set of arms serves them all
    /// ([`ses_mail_manager`]).
    MailManagerResource(ses_mail_manager::Resource),
    /// The seven resources of the Amazon SES API v2 control plane a template declares: the
    /// configuration set `CreateConfigurationSet` makes, the event destination
    /// `CreateConfigurationSetEventDestination` adds to one, the
    /// contact list `CreateContactList` makes, the dedicated IP pool `CreateDedicatedIpPool`
    /// makes, the multi-region endpoint `CreateMultiRegionEndpoint` makes, the tenant
    /// `CreateTenant` makes and the account's VDM configuration `PutAccountVdmAttributes`
    /// writes, each removed by that API's own `Delete…` — and the VDM configuration by the
    /// same `Put…` switching the facility back off, since the account always has one.
    /// Everything about their identities is the DECLARATION's: each is addressed by the name
    /// it was created under (an event destination by its own name beside the set that holds
    /// it), and the VDM configuration is the account's singleton. Each value names which of
    /// the seven the declaration is, so the one set of arms serves them all
    /// ([`ses_v2_resources`]).
    SesV2Resource(ses_v2_resources::Resource),
    /// The five `AWS::IVS::*` real-time resources the Amazon IVS real-time (stages) control
    /// plane makes: the transcoding settings `CreateEncoderConfiguration` makes, the signing
    /// key `ImportPublicKey` records, the stage `CreateStage` makes, the ingest endpoint
    /// `CreateIngestConfiguration` makes for a stage and the Amazon S3 destination
    /// `CreateStorageConfiguration` makes, each removed by that service's own `Delete…`.
    /// Every one of the five carries the ARN that service MINTED, read off the create's own
    /// answer, which is the identity a `Ref` resolves to and the handle every later call on
    /// the resource takes. Each value names which of the five the declaration is, so the one
    /// set of arms serves them all ([`ivs_realtime`]).
    IvsRealTimeResource(ivs_realtime::Resource),
    /// The five `AWS::IVS::*` LOW-LATENCY resources the Amazon IVS streaming control plane
    /// makes: the channel `CreateChannel` makes, the stream key `CreateStreamKey` makes for
    /// one channel, the playback key pair `ImportPlaybackKeyPair` records, the recording
    /// destination `CreateRecordingConfiguration` makes and the playback restriction policy
    /// `CreatePlaybackRestrictionPolicy` makes, each read by that service's own `Get…` and
    /// removed by its own `Delete…`. Every one of the five carries the ARN that service
    /// MINTED, read off the create's own answer, which is the identity a `Ref` resolves to and
    /// the handle every later call on the resource takes. Each value names which of the five
    /// the declaration is, so the one set of arms serves them all ([`ivs_resources`]).
    IvsResource(ivs_resources::Resource),
    /// The two `AWS::IVSChat::*` resources the Amazon IVS Chat control plane makes: the chat
    /// room `CreateRoom` makes and the logging configuration `CreateLoggingConfiguration`
    /// records chat activity to, each changed by that service's own `Update…` and removed by
    /// its own `Delete…`. Either carries the ARN that service MINTED, read off the create's
    /// own answer, which is the identity a `Ref` resolves to and the `identifier` every later
    /// call on the resource takes. Each value names which of the two the declaration is, so the
    /// one set of arms serves both ([`ivschat_resources`]).
    IvsChatResource(ivschat_resources::Resource),
    /// The five `AWS::MediaPackageV2::*` resources the AWS Elemental MediaPackage v2
    /// live-video control plane makes: the channel group `CreateChannelGroup` makes, the
    /// channel `CreateChannel` makes inside one group, the IAM policy `PutChannelPolicy`
    /// attaches to one channel, the origin endpoint `CreateOriginEndpoint` makes on one
    /// channel and the policy `PutOriginEndpointPolicy` attaches to one endpoint, each
    /// removed by that service's own `Delete…`. Nothing about any of their identities is that
    /// service's to MINT: every call about one takes the HIERARCHY of names a declaration
    /// states, and the ARN of a named resource is that path under the account and Region. Each
    /// value names which of the five the declaration is, so the one set of arms serves them
    /// all ([`mediapackagev2_resources`]).
    MediaPackageV2Resource(mediapackagev2_resources::Resource),
    /// `AWS::AIOps::InvestigationGroup`: the per-Region investigation group Amazon CloudWatch
    /// investigations' own `CreateInvestigationGroup` makes, `UpdateInvestigationGroup`
    /// reconfigures and `DeleteInvestigationGroup` removes. That service MINTS the `arn` the
    /// type publishes — the `identifier` every investigation-group API takes — so it is read
    /// off that create's own answer and is the identity a `Ref` resolves to. The group's
    /// resource POLICY is a property of the same type and a call of its own
    /// (`PutInvestigationGroupPolicy` / `DeleteInvestigationGroupPolicy`), which those arms
    /// make beside the create and the update ([`aiops_investigation_groups`]).
    AiOpsInvestigationGroup,
    /// `AWS::GameLift::Build` and `AWS::GameLift::Script`: the custom game server build and
    /// the Realtime script Amazon GameLift Servers' own `CreateBuild` and `CreateScript`
    /// record for the zip file at the Amazon S3 location the template names, `UpdateBuild` and
    /// `UpdateScript` change and `DeleteBuild` and `DeleteScript` remove. That service MINTS
    /// each identity — neither create takes an identifier and each answers the
    /// `build-…`/`script-…` id it drew with the ARN built around it — so the id it answered is
    /// the resource's physical id and the identity a `Ref` resolves to
    /// ([`gamelift_resources`]).
    GameLiftBuild,
    GameLiftScript,
    /// The six `AWS::GameLift::*` game-hosting ESTATE types: the routing ALIAS, a custom
    /// LOCATION, a hosting FLEET, a game session QUEUE, a matchmaking RULE SET and a
    /// matchmaking CONFIGURATION, each created by that service's own `Create…`, read back by
    /// its own read, changed by its own `Update…` where it publishes one and removed by its own
    /// `Delete…`. That service MINTS an alias's and a fleet's identity — neither create takes
    /// an identifier, and each answers the `alias-…`/`fleet-…` id it drew — while the other
    /// four are addressed by the NAME their declaration states. Each value names which of the
    /// six the declaration is, so the one set of arms serves them all ([`gamelift_estate`]).
    GameLiftEstate(gamelift_estate::Resource),
    /// One of the four `AWS::AppStream::*` types a template declares in the Amazon AppStream
    /// 2.0 control plane: the streaming FLEET, the STACK users connect through, the
    /// ASSOCIATION that wires one to the other, and the IMAGE BUILDER an image is produced on.
    /// That service mints no identifier for any of them — every call that names a fleet, a
    /// stack or an image builder takes its `Name` — so each is addressed by the name its
    /// declaration states, while the association IS the pair of names `AssociateFleet`
    /// records. Each value names which of the four the declaration is, so the one set of arms
    /// serves them all ([`appstream_resources`]).
    AppStreamResource(appstream_resources::Resource),
    /// One of the seven further `AWS::AppStream::*` types a template declares in that same
    /// control plane: the APP BLOCK a virtual hard disk is stored as, the APPLICATION an
    /// Elastic fleet streams, the DIRECTORY CONFIG a streaming resource joins a domain
    /// through, the ENTITLEMENT that decides which applications a federated identity reaches,
    /// the USER of the account's own pool, and the two BINDINGS — an application entitled to
    /// an entitlement, and a user entitled to a stack. An app block and an application are
    /// addressed by the ARN that service builds around their name; the other five declare no
    /// identifier at all and are the values their declaration states. Each value names which
    /// of the seven the declaration is, so the one set of arms serves them all
    /// ([`appstream_estate`]).
    AppStreamEstate(appstream_estate::Resource),
    /// One of the five `AWS::ImageBuilder::*` types a template declares in the EC2 Image
    /// Builder control plane: the COMPONENT a recipe installs, the CONTAINER RECIPE that
    /// describes the image, the INFRASTRUCTURE CONFIGURATION the build runs on, the
    /// DISTRIBUTION CONFIGURATION the output is published through and the IMAGE PIPELINE that
    /// ties them together. That service MINTS the ARN every call on one of them takes — it
    /// carries a normalized form of the name beside the semantic version, and a component's
    /// also the build number that service counted — so each resource's identity is the ARN its
    /// create answered with, while the create carries the NAME CloudFormation decided. Each
    /// value names which of the five the declaration is, so the one set of arms serves them all
    /// ([`imagebuilder_resources`]).
    ImageBuilderResource(imagebuilder_resources::Resource),
    /// `AWS::EC2::InstanceConnectEndpoint`: the EC2 Instance Connect Endpoint
    /// `CreateInstanceConnectEndpoint` makes in the subnet the declaration names, which
    /// `DescribeInstanceConnectEndpoints` reports and `DeleteInstanceConnectEndpoint` takes
    /// away. Amazon EC2 MINTS the `eice-…` id every call on one takes — the id this type's
    /// `Ref` returns — so that id is the resource's physical id. The create leaves the endpoint
    /// `create-in-progress` and the delete leaves it `delete-in-progress`, so the resource's
    /// creation and its deletion are each held open on that service's own report of it
    /// ([`ec2_instance_connect_endpoints`]).
    Ec2InstanceConnectEndpoint,
    /// `AWS::EC2::PlacementGroup`: the placement group `CreatePlacementGroup` makes "in which to
    /// launch instances", which `DescribePlacementGroups` reports and `DeletePlacementGroup` takes
    /// away. "Ref returns the name of the placement group" and the type publishes no name property
    /// at all, so the group is created under the name CloudFormation decided — this resource's
    /// physical id — and the id and ARN Amazon EC2 minted beside it are what the create publishes.
    /// Every property of the type is create-only, so a changed declaration replaces the group
    /// ([`ec2_placement_groups`]).
    Ec2PlacementGroup,
    /// One of the three further `AWS::ServiceCatalog::*` types a template declares: the TAG
    /// OPTION that service's own `CreateTagOption` makes, the binding of one to a portfolio or
    /// a product its `AssociateTagOptionWithResource` records, and the access to a portfolio
    /// its `AssociatePrincipalWithPortfolio` grants. Service Catalog MINTS the tag option's
    /// `Id` — the handle every call on one takes, which that type's `Ref` returns — while each
    /// association is identified by what it binds. Each value names which of the three the
    /// declaration is, so the one set of arms serves them all
    /// ([`service_catalog_tag_options`]).
    ServiceCatalogTagOptionResource(service_catalog_tag_options::Resource),
    /// `AWS::HealthLake::FHIRDatastore`: the FHIR-enabled data store AWS HealthLake's own
    /// `CreateFHIRDatastore` makes and `DeleteFHIRDatastore` removes. That service MINTS the
    /// `DatastoreId` the type's `Ref` returns, and the ARN and the FHIR endpoint built around
    /// it, so each is read off its own report of the store. The create leaves the store
    /// `CREATING` and the delete leaves it `DELETING`, so the resource's creation and its
    /// deletion are each held open on that report ([`healthlake_resources`]).
    HealthLakeFhirDatastore,
    /// `AWS::HealthLake::DataTransformationProfile`: the data transformation profile the same
    /// control plane's `CreateDataTransformationProfile` makes in DRAFT state and
    /// `DeleteDataTransformationProfile` removes. That service mints the `ProfileId` the type
    /// publishes, and the ARN built around it is what its `Ref` returns — the handle that
    /// service's own tagging surface addresses a profile by, which is what the create reads
    /// back to establish the identity the stack publishes ([`healthlake_resources`]).
    HealthLakeDataTransformationProfile,
    /// `AWS::HealthImaging::Datastore`: the medical-imaging data store AWS HealthImaging's own
    /// `CreateDatastore` makes and `DeleteDatastore` removes. That service MINTS the
    /// `DatastoreId` the type's `Ref` returns, so the ARN built around it, the status it
    /// reports the store in and the two instants of its clock are read off its own report of
    /// the store. The create leaves the store `CREATING` and the delete leaves it `DELETING`,
    /// so the resource's creation and its deletion are each held open on that report
    /// ([`health_imaging_datastores`]).
    HealthImagingDatastore,
    /// `AWS::SSMQuickSetup::ConfigurationManager`: the Quick Setup configuration manager
    /// `CreateConfigurationManager` makes — "a collection of desired state configurations for
    /// multiple configuration definitions" — which `UpdateConfigurationManager` renames and
    /// re-describes and `DeleteConfigurationManager` removes. That service MINTS the
    /// `ManagerArn` the type publishes — the handle every call on a manager takes — so it is
    /// read off that create's own answer and is the identity a `Ref` resolves to. The create
    /// leaves the manager's deployment still rolling out, and the delete leaves it being torn
    /// down, so the resource's creation and its deletion are each held open on that service's
    /// own report of the manager ([`ssm_quicksetup_configuration_managers`]).
    SsmQuickSetupConfigurationManager,
    /// `AWS::DirectConnect::DirectConnectGateway`: the "intermediate object that enables
    /// you to connect a set of virtual interfaces and virtual private gateways" AWS Direct
    /// Connect's own `CreateDirectConnectGateway` makes. Its arms are
    /// [`directconnect_resources`]'.
    DirectConnectGateway,
    /// `AWS::DirectConnect::ResiliencyGroup`: the group that service's own
    /// `CreateResiliencyGroup` makes, which "lets you group Direct Connect connections
    /// together and manage them as a single unit to meet a target resiliency model". Its
    /// arms are [`directconnect_resources`]' too.
    DirectConnectResiliencyGroup,
    /// `AWS::IoTCoreDeviceAdvisor::SuiteDefinition`: the test suite AWS IoT Core Device
    /// Advisor's own `CreateSuiteDefinition` records, `UpdateSuiteDefinition` reconfigures and
    /// `DeleteSuiteDefinition` removes. That service DRAWS the `suiteDefinitionId` the type
    /// publishes — the handle every suite-definition API takes — so it is read off that
    /// create's own answer and is the identity a `Ref` resolves to
    /// ([`iot_core_device_advisor_suite_definitions`]).
    IotCoreDeviceAdvisorSuiteDefinition,
    /// `AWS::IoTSiteWise::AssetModel`: the standardized definition every asset of a kind is
    /// created from, which IoT SiteWise's own `CreateAssetModel` records, `UpdateAssetModel`
    /// rewrites in place and `DeleteAssetModel` removes. That service DRAWS the `assetModelId`
    /// the type publishes — the handle every asset-model API takes — so it is read off that
    /// create's own answer and is the identity a `Ref` resolves to. Its writes are
    /// asynchronous: a written model is `CREATING`, `UPDATING` or `PROPAGATING` until that
    /// service has applied the definition, so the resource is held open on its own report of
    /// the model ([`iotsitewise_asset_models`]).
    IotSiteWiseAssetModel,
    /// `AWS::BCM::Dashboard` and `AWS::BCM::ScheduledReport`: the Billing and Cost
    /// Management Dashboards dashboard `CreateDashboard` makes under the name the template
    /// states, and the scheduled report `CreateScheduledReport` makes ON one of those
    /// dashboards; each `Update…` changes one and each `Delete…` removes it. That service
    /// MINTS the `arn` either type publishes — the handle every call on the resource takes —
    /// so it is read off that create's own answer and is the identity a `Ref` resolves to
    /// ([`bcm_dashboards`]).
    BcmDashboard,
    BcmScheduledReport,
    /// `AWS::ApplicationSignals::ServiceLevelObjective`: the objective CloudWatch Application
    /// Signals' own `CreateServiceLevelObjective` makes under the name the template states,
    /// `UpdateServiceLevelObjective` changes and `DeleteServiceLevelObjective` removes. Its
    /// ARN carries that name, so it is the identity the naming rules already compute for the
    /// type — the `Id` every call on an objective takes ([`application_signals`]).
    ApplicationSignalsServiceLevelObjective,
    /// `AWS::ApplicationSignals::GroupingConfiguration`: the ONE grouping configuration that
    /// service keeps per account and Region, which `PutGroupingConfiguration` is documented to
    /// create or update and `DeleteGroupingConfiguration` removes. The put is therefore this
    /// type's create and its update alike, and neither call takes an identifier: the resource
    /// is the account's own configuration.
    ApplicationSignalsGroupingConfiguration,
    /// `AWS::ApplicationSignals::InstrumentationConfig`: the dynamic instrumentation point
    /// that service's own `CreateInstrumentationConfiguration` records for one code location
    /// and `DeleteInstrumentationConfiguration` removes. A configuration is immutable after
    /// creation, so the type has no update arm; that service MINTS the ARN the type publishes —
    /// around the `LocationHash` it computes — so it is read off that create's own answer and
    /// is the identity a `Ref` resolves to.
    ApplicationSignalsInstrumentationConfig,
    /// `AWS::CleanRoomsML::TrainingDataset`: the metadata record Clean Rooms ML's own
    /// `CreateTrainingDataset` makes for a Glue table, which `DeleteTrainingDataset` removes by
    /// the `trainingDatasetArn` that service minted — the ARN this type's `Ref` returns and
    /// this resource's physical id ([`cleanrooms_ml_training_datasets`]).
    CleanRoomsMlTrainingDataset,
    /// `AWS::CleanRooms::Collaboration`, `AWS::CleanRooms::Membership`,
    /// `AWS::CleanRoomsML::ConfiguredModelAlgorithm` and
    /// `AWS::CleanRoomsML::ConfiguredModelAlgorithmAssociation`: the collaboration and the
    /// membership Clean Rooms' own `CreateCollaboration` and `CreateMembership` make, and the
    /// container configuration and its in-collaboration association Clean Rooms ML's own
    /// `CreateConfiguredModelAlgorithm` and `CreateConfiguredModelAlgorithmAssociation` make.
    /// Each owning service MINTS the resource's identity — the uuid a collaboration and a
    /// membership are addressed by, the ARN either Clean Rooms ML resource is — so it is read
    /// off that create's own answer and is this resource's physical id and what a `Ref`
    /// resolves to ([`cleanrooms_estate`]).
    CleanRoomsCollaboration,
    CleanRoomsMembership,
    CleanRoomsMlConfiguredModelAlgorithm,
    CleanRoomsMlConfiguredModelAlgorithmAssociation,
    /// `AWS::CleanRooms::ConfiguredTable`, `AWS::CleanRooms::ConfiguredTableAssociation`,
    /// `AWS::CleanRooms::AnalysisTemplate` and `AWS::CleanRooms::PrivacyBudgetTemplate`: the
    /// table Clean Rooms' own `CreateConfiguredTable` configures for use in a collaboration, the
    /// association `CreateConfiguredTableAssociation` makes of one inside a membership, and the
    /// analysis and privacy budget templates `CreateAnalysisTemplate` and
    /// `CreatePrivacyBudgetTemplate` make for a membership. Clean Rooms MINTS each resource's
    /// uuid, so it is read off that create's own answer; a configured table is addressed by that
    /// uuid alone, while the other three are sub-resources of ONE membership and are addressed
    /// by the uuid together with it, which is each of those types' primary identifier and this
    /// resource's physical id ([`cleanrooms_tables`]).
    CleanRoomsConfiguredTable,
    CleanRoomsConfiguredTableAssociation,
    CleanRoomsAnalysisTemplate,
    CleanRoomsPrivacyBudgetTemplate,
    /// `AWS::CloudHSM::Cluster`: the cluster of hardware security modules CloudHSM's own
    /// `CreateCluster` places in the subnets the declaration states, which `DeleteCluster`
    /// removes by the `ClusterId` that service minted — the id inside the ARN this type's `Ref`
    /// returns and this resource's physical id. That create is asynchronous and leaves the
    /// cluster in a state that takes no HSM, so the resource's creation is held open until that
    /// service reports the cluster created; its delete is asynchronous too, and ends in the
    /// `DELETED` state that service goes on reporting the cluster in
    /// ([`cloudhsm_clusters`]).
    CloudHsmCluster,
    /// `AWS::AmplifyUIBuilder::Component`, `::Form` and `::Theme`: the three user-interface
    /// entities of an Amplify app environment, which Amplify UI Builder's own
    /// `CreateComponent`, `CreateForm` and `CreateTheme` make under the name the template
    /// states, the matching `Update…` changes and the matching `Delete…` removes. That service
    /// MINTS the `id` each type publishes — the `Uuid` every call on the entity is addressed by,
    /// beside the app and the environment its URI carries — so it is read off that create's own
    /// answer and is the identity a `Ref` resolves to. One variant per type, each dispatching to
    /// the arms of [`amplify_ui_builder`] with the entity it names.
    AmplifyUiBuilderComponent,
    AmplifyUiBuilderForm,
    AmplifyUiBuilderTheme,
    /// `AWS::Amplify::App`: the hosting application AWS Amplify's own `CreateApp` makes under
    /// the name the template states, `UpdateApp` changes and `DeleteApp` removes — the parent
    /// every branch, domain and Amplify UI Builder entity of an app hangs off. That service
    /// MINTS the `appId` and the `appArn` the type publishes, so both are read off that
    /// create's own answer and the ARN is the identity a `Ref` resolves to.
    AmplifyApp,
    /// `AWS::Amplify::Branch`: the branch of such an app AWS Amplify's own `CreateBranch`
    /// makes under the name the template states, `UpdateBranch` changes and `DeleteBranch`
    /// removes — the unit that service hosts, which every `GetBranch`, `ListBranches` and
    /// deployment call addresses. That service builds the `branchArn` the type publishes around
    /// the `appId` it minted for the app, so it is read off that create's own answer and is the
    /// identity a `Ref` resolves to.
    AmplifyBranch,
    /// `AWS::MWAA::Environment`: the Apache Airflow environment Amazon Managed Workflows for
    /// Apache Airflow's `CreateEnvironment` creates under the name the template states,
    /// `UpdateEnvironment` reconfigures and `DeleteEnvironment` removes. The name IS the
    /// handle every operation on one takes, so it is the physical id the naming rules already
    /// compute for the type; both of those lifecycle changes are asynchronous, so the
    /// resource's creation and its deletion are each held open on that service's own report
    /// of the environment.
    MwaaEnvironment,
    /// `AWS::DirectoryService::MicrosoftAD` and `AWS::DirectoryService::SimpleAD`: the two
    /// directories of Directory Service's own control plane, which `CreateMicrosoftAD` and
    /// `CreateDirectory` make in the caller's VPC, `EnableSso`/`DisableSso` turn single sign-on
    /// over on and `DeleteDirectory` removes. That service MINTS the `DirectoryId` either type
    /// publishes — the handle every operation on a directory takes — so it is read off that
    /// create's own answer and is the identity a `Ref` resolves to. Both lifecycle changes are
    /// asynchronous, so the resource's creation and its deletion are each held open on that
    /// service's own description of the directory. Which of the two types it is travels with
    /// the variant ([`directory_service_directories::DirectoryKind`]).
    DirectoryServiceDirectory(directory_service_directories::DirectoryKind),
    /// `AWS::XRay::SamplingRule`: a sampling rule of AWS X-Ray, which
    /// `CreateSamplingRule` creates under the rule name its declaration states and
    /// `DeleteSamplingRule` deletes. X-Ray mints the `RuleARN` that type's `Ref`
    /// returns and every call on a rule can address it by.
    XraySamplingRule,
    /// `AWS::XRay::Group`: a trace group of AWS X-Ray, which `CreateGroup` creates under
    /// the group name the declaration states and `DeleteGroup` deletes. X-Ray mints the
    /// `GroupARN` that type's `Ref` returns — "Ref returns the group ARN" — which is also
    /// its one published `Fn::GetAtt` attribute and a handle every call on a group takes.
    XrayGroup,
    /// `AWS::XRay::ResourcePolicy`: the resource-based policy of AWS X-Ray that grants other
    /// accounts and services trace ingestion, which `PutResourcePolicy` stores under the
    /// `PolicyName` the declaration states and `DeleteResourcePolicy` removes. That put both
    /// CREATES and UPDATES the policy of a name, and the name is the handle every call on one
    /// takes — "Ref returns the policy name" — so it is the physical id the naming rules
    /// already compute for the type and nothing about the policy is service-assigned
    /// ([`xray_resource_policies`]).
    XrayResourcePolicy,
    /// `AWS::Synthetics::Canary`: the CloudWatch Synthetics canary that service's own
    /// `CreateCanary` makes under the name the template states and `DeleteCanary` removes. The
    /// name IS the handle every operation on a canary takes, so it is the physical id the
    /// naming rules already compute for the type; the `Id` Synthetics mints for the canary and
    /// the layer ARN it stores the script in are read off that create's own answer. That create
    /// answers the canary `CREATING`, in which it runs nothing, so the resource's creation is
    /// held open on that service's own report of it ([`synthetics_resources`]).
    SyntheticsCanary,
    /// `AWS::Synthetics::Group`: the group of that same service, which `CreateGroup` makes
    /// under the name the template states and `DeleteGroup` removes. The name is the handle
    /// every operation on a group takes and what the type's `Ref` returns, so it is the
    /// physical id the naming rules compute; the `Id` that service mints — the type's one
    /// published `Fn::GetAtt` attribute — is read off the create's answer.
    SyntheticsGroup,
    /// `AWS::Detective::Graph`: the behavior graph Amazon Detective's own `CreateGraph` makes
    /// for the calling account and `DeleteGraph` removes. That service DRAWS the `GraphArn`
    /// this type's `Ref` returns — "Ref returns the ARN of the behavior graph", which is also
    /// its one published `Fn::GetAtt` attribute and the handle every call on a graph takes —
    /// so the ARN it answered is the resource's physical id ([`detective_graphs`]).
    DetectiveGraph,
    /// The four `AWS::GlobalAccelerator::*` types: the accelerator, one of its listeners, one
    /// of that listener's endpoint groups, and a cross-account attachment. Each create takes
    /// no identifier for the resource and answers the ARN Global Accelerator MINTED — which is
    /// what the type's `Ref` returns, its own published ARN attribute and the handle every
    /// later call on the resource takes — so the variant carries which of the four the
    /// declaration is ([`global_accelerator`]).
    GlobalAccelerator(global_accelerator::Resource),
    /// `AWS::CodeGuruProfiler::ProfilingGroup`: the profiling group Amazon CodeGuru Profiler's
    /// own `CreateProfilingGroup` makes under the name the declaration states and
    /// `DeleteProfilingGroup` removes. "Ref returns the profiling group name" — the
    /// `profilingGroupName` every later call of that service on a group binds as its URI label
    /// — so the name is the physical id the naming rules already compute for the type, and the
    /// ARN that service identifies the group by, which is the type's one published attribute,
    /// is read off the create's own answer
    /// ([`codeguruprofiler_profiling_groups`]).
    CodeGuruProfilerProfilingGroup,
    /// `AWS::InternetMonitor::Monitor`: the monitor Amazon CloudWatch Internet Monitor's own
    /// `CreateMonitor` makes under the name the declaration states, `UpdateMonitor` changes and
    /// `DeleteMonitor` removes. "Ref returns the monitor name" — the `MonitorName` every later
    /// call of that service on a monitor binds as its URI label — so the name is the physical id
    /// the naming rules already compute for the type, and the ARN that service holds the monitor
    /// under, the two instants of its clock and the state of its measurement pipeline are read off
    /// its own report of the monitor. A created monitor is answered `PENDING`, so the resource is
    /// held open until that service reports it settled
    /// ([`internetmonitor_monitors`]).
    InternetMonitorMonitor,
    /// The three `AWS::SecurityHub::*V2` types: the subscription the V2 service is enabled
    /// through, the account's cross-Region aggregator and one automation rule of that
    /// subscription. Each is created in Security Hub itself and identified by the ARN that
    /// service answers — which is what each type's `Ref` returns and the handle every later
    /// call on the resource takes — so the variant carries which of the three the declaration
    /// is ([`securityhub_v2`]).
    SecurityHubV2(securityhub_v2::Resource),
    /// `AWS::InspectorV2::Filter`: the finding filter Amazon Inspector's own `CreateFilter`
    /// records and `DeleteFilter` removes. That create takes no identifier at all — the
    /// declaration states the filter's name, criteria and action — and answers the `arn` it
    /// drew, which is what this type's `Ref` returns, its one read-only value and the handle
    /// every later call on a filter takes, so that ARN is the resource's physical id
    /// ([`inspectorv2_resources`]).
    InspectorV2Filter,
    /// `AWS::InspectorV2::CodeSecurityScanConfiguration`: the code-security scan configuration
    /// the same service's own `CreateCodeSecurityScanConfiguration` records,
    /// `GetCodeSecurityScanConfiguration` reads back and
    /// `DeleteCodeSecurityScanConfiguration` removes. It takes no identifier either, and
    /// answers the `scanConfigurationArn` it minted — the type's `Ref`, its one read-only
    /// value and the handle every later call takes — so that ARN is the resource's physical
    /// id ([`inspectorv2_resources`]).
    InspectorV2CodeSecurityScanConfiguration,
    /// `AWS::Chatbot::CustomAction`: the parameterized command AWS Chatbot's own
    /// `CreateCustomAction` stores under the `ActionName` the declaration states and
    /// `DeleteCustomAction` removes. "Ref returns the CustomActionArn", which is also the type's
    /// one published `Fn::GetAtt` attribute and the handle every call on an action takes — and
    /// that ARN carries the declared name, so nothing of the identity is that service's to mint
    /// ([`chatbot_custom_actions`]). A changed `Definition`, `AliasName` or `Attachments` is
    /// applied in place by that service's own `UpdateCustomAction`.
    ChatbotCustomAction,
    /// `AWS::Config::ConfigurationRecorder`: the configuration recorder of AWS Config,
    /// which `PutConfigurationRecorder` creates under the name the template states and
    /// `DeleteConfigurationRecorder` deletes.
    ConfigConfigurationRecorder,
    /// `AWS::Config::DeliveryChannel`: the channel that recorder delivers through, which
    /// `PutDeliveryChannel` creates and `DeleteDeliveryChannel` deletes.
    ConfigDeliveryChannel,
    /// `AWS::Config::ConfigRule`: a Config rule, which `PutConfigRule` creates under the
    /// rule name the template states and `DeleteConfigRule` deletes. Config mints the ARN
    /// and the rule id the type publishes, so both are read off that service's own read of
    /// the rule.
    ConfigConfigRule,
    /// `AWS::MemoryDB::ParameterGroup` and `AWS::MemoryDB::SubnetGroup`: the two
    /// configuration groups an Amazon MemoryDB cluster is assembled from, which that
    /// service's own `CreateParameterGroup`/`CreateSubnetGroup` make under the name the
    /// template states and the matching `Delete…` removes. The name IS the handle every
    /// call on a group takes, so it is the physical id the naming rules already compute for
    /// the type; the ARN each type publishes is the one that service minted, read off its
    /// own answer. Which group it is travels with the variant
    /// ([`memorydb_groups::Group`]).
    MemoryDbGroup(memorydb_groups::Group),
    /// `AWS::MemoryDB::User` and `AWS::MemoryDB::ACL`: the access-control pair an Amazon
    /// MemoryDB cluster's credentials are issued through, which that service's own
    /// `CreateUser`/`CreateACL` make under the name the template states, `UpdateUser`/
    /// `UpdateACL` reconfigure and the matching `Delete…` removes. The name IS the handle
    /// every call on one takes, so it is the physical id the naming rules already compute for
    /// the type; the ARN and the status each type publishes are the ones that service
    /// reported, read off its own answers. Which of the two it is travels with the variant
    /// ([`memorydb_access::Access`]).
    MemoryDbAccess(memorydb_access::Access),
    /// `AWS::Events::EventBus`: an Amazon EventBridge event bus, which `CreateEventBus`
    /// creates under the name the template states and `DeleteEventBus` deletes. The name is
    /// the identifier every EventBridge call on a bus takes, so it is the physical id the
    /// naming rules compute for the type — and what a rule, a policy or a rule target of the
    /// same stack resolves the bus by.
    EventsEventBus,
    /// `AWS::Events::EventBusPolicy`: one statement on an event bus's resource policy, which
    /// `PutPermission` installs under the declaration's `StatementId` and `RemovePermission`
    /// revokes by that same id.
    EventsEventBusPolicy,
    /// `AWS::Events::Archive`: the record of the events ONE event bus routes, which
    /// `CreateArchive` makes under the name the template states, `UpdateArchive` reconfigures
    /// and `DeleteArchive` removes. That name is the identifier every EventBridge call on an
    /// archive takes, so it is the physical id the naming rules compute for the type
    /// ([`event_buses`]).
    EventsArchive,
    /// `AWS::Events::Connection`: the authorization an api destination invokes its endpoint
    /// with, which `CreateConnection` makes under the name the template states,
    /// `UpdateConnection` reconfigures and `DeleteConnection` removes. The name is the
    /// identifier every call on a connection takes; the ARN that service mints and the secret
    /// it stores the credentials in are read off its own answers ([`event_connections`]).
    EventsConnection,
    /// `AWS::Events::ApiDestination`: the HTTP invocation endpoint a rule target can address,
    /// which `CreateApiDestination` makes under the name the template states,
    /// `UpdateApiDestination` reconfigures and `DeleteApiDestination` removes. The destination
    /// is bound to the connection its `ConnectionArn` names, so a declaration naming one that
    /// does not exist is refused by that service and FAILS the resource ([`event_connections`]).
    EventsApiDestination,
    /// `AWS::Events::Endpoint`: the global endpoint a pair of event buses is published behind,
    /// which `CreateEndpoint` makes under the name the template states, `UpdateEndpoint`
    /// reconfigures and `DeleteEndpoint` removes. That create leaves the endpoint `CREATING`,
    /// in which EventBridge has published no address for it, so the resource's creation is held
    /// open until that service reports it `ACTIVE` ([`event_endpoints`]).
    EventsEndpoint,
    /// `AWS::Rbin::Rule`: the Recycle Bin retention rule `CreateRule` makes for the resource
    /// type the declaration names, `UpdateRule` reconfigures and `DeleteRule` removes. That
    /// service MINTS the rule's identifier and the ARN built around it — the create takes no
    /// identifier at all — so the ARN it answered is the resource's physical id, and the
    /// identifier inside it is the handle every call on a rule takes
    /// ([`rbin_rules`]).
    RbinRule,
    /// `AWS::KinesisVideo::Stream` and `AWS::KinesisVideo::SignalingChannel`: the video stream
    /// and the WebRTC signaling channel Amazon Kinesis Video Streams' own `CreateStream` and
    /// `CreateSignalingChannel` make under the name the template states, and the matching
    /// `Delete…` removes. That name IS the handle every call of that service on either resource
    /// takes, so it is the physical id the naming rules already compute for the type, and the
    /// ARN each type publishes is the one that service minted — its resource path carries the
    /// instant the record was made — so it is read off that service's own answer. Both creates
    /// leave the resource `CREATING`, in which it serves no client, so each resource's creation
    /// is held open on that service's own report of it; a stream's delete only MARKS it for
    /// deletion, so the removal is held open the same way. Which resource it is travels with the
    /// variant ([`kinesis_video::Resource`]).
    KinesisVideoResource(kinesis_video::Resource),
    /// `AWS::KinesisAnalyticsV2::Application` and `AWS::KinesisAnalyticsV2::Snapshot`: the
    /// Managed Service for Apache Flink application `CreateApplication` makes under the name the
    /// template states, `UpdateApplication` reconfigures and `DeleteApplication` removes, and
    /// the enhanced snapshot of one that `CreateSnapshot` makes and `DeleteSnapshot` removes.
    /// Each name IS the handle every call of that service on the resource takes, so it stays the
    /// physical id the naming rules compute for the type, and neither type publishes an
    /// attribute of its own. A created application is `READY`, so its creation is finished where
    /// the create answers; a created snapshot is `CREATING` and carries no state until that
    /// service reports it `READY`, so its creation is held open on that service's own report of
    /// it. Which resource it is travels with the variant
    /// ([`kinesisanalyticsv2_applications::Resource`]).
    KinesisAnalyticsV2Resource(kinesisanalyticsv2_applications::Resource),
    /// `AWS::DLM::LifecyclePolicy`: the Amazon Data Lifecycle Manager lifecycle policy
    /// `CreateLifecyclePolicy` makes out of the configuration the declaration states,
    /// `UpdateLifecyclePolicy` reconfigures and `DeleteLifecyclePolicy` removes. That service
    /// MINTS the policy's id — the create takes no identifier at all — so the `PolicyId` it
    /// answered is the resource's physical id and the handle every call on a policy takes, and
    /// the `PolicyArn` it built around that id is the one attribute the type publishes
    /// ([`dlm_lifecycle_policies`]).
    DlmLifecyclePolicy,
    /// `AWS::Omics::RunGroup`: the AWS HealthOmics run group `CreateRunGroup` makes out of the
    /// name and the caps the declaration states, `UpdateRunGroup` reconfigures and
    /// `DeleteRunGroup` removes. That service MINTS the group's id — the create takes no
    /// identifier at all — so the `id` it answered is the resource's physical id and the `id`
    /// label every call on a group takes, and the ARN it built around that id and the instant it
    /// recorded the group at are the attributes the type publishes beside it
    /// ([`omics_run_groups`]).
    OmicsRunGroup,
    /// `AWS::Omics::ReferenceStore`, `AWS::Omics::SequenceStore`, `AWS::Omics::RunCache`,
    /// `AWS::Omics::Workflow` and `AWS::Omics::WorkflowVersion`: the two HealthOmics STORES,
    /// the run cache and the workflow and workflow VERSION that service's own `Create…` makes,
    /// its own `Update…` reconfigures where it publishes one and its own `Delete…` removes.
    /// That service MINTS each resource's identity — every create takes no identifier for the
    /// resource itself — so what it answered is the resource's physical id: the store `id` or
    /// the workflow `id` for the three types whose `Ref` is that identifier, and the ARN it
    /// built for the run cache and the version, whose `Ref` is that ARN. Which resource it is
    /// travels with the variant ([`omics_resources::Resource`]).
    OmicsResource(omics_resources::Resource),
    /// `AWS::ResilienceHubV2::*`: the five AWS Resilience Hub V2 resources a template declares
    /// — the resilience POLICY, the SERVICE, one FUNCTION of such a service, the SYSTEM and one
    /// USER JOURNEY of such a system — each created by that control plane's own `Create…`,
    /// reconfigured by its own `Update…` and removed by its own `Delete…`. A policy, a service
    /// and a system are each identified by the ARN that service MINTED, read off the create's
    /// own answer; the two CHILDREN carry no ARN at all and are addressed by the parent the
    /// call binds beside the identifier that service minted, so each one's physical id is the
    /// two joined. Each value names which of the five the declaration is, so the one set of
    /// arms serves them all ([`resiliencehubv2`]).
    ResilienceHubV2(resiliencehubv2::Resource),
    /// `AWS::DataZone::{Domain,Project,EnvironmentProfile,ProjectProfile}`: the governance
    /// DOMAIN Amazon DataZone's own `CreateDomain` makes and the three resources a domain
    /// HOLDS — the project, the environment profile an environment is created from and the
    /// project profile a project is created from — each created by that control plane's own
    /// `Create…`, reconfigured by its own `Update…` where this emulator serves one, and
    /// removed by its own `Delete…`. That service MINTS every identifier: a domain is
    /// addressed by the `DomainId` it answered, and each resource a domain holds by that
    /// domain beside the identifier minted for the resource itself, so the resource's
    /// physical id is the two joined. Each value names which of the four the declaration is,
    /// so the one set of arms serves them all ([`datazone_resources`]).
    DataZoneResource(datazone_resources::Resource),
    /// `AWS::NetworkSecurityManager::{Rule,Template,Policy,Scope}`: the rule, the template,
    /// the policy and the scope AWS Network Security Manager's own `CreateRule`,
    /// `CreateTemplate`, `CreatePolicy` and `CreateScope` make, the matching `Update…`
    /// reconfigures and `Delete…` removes. That service MINTS each entity's `…Id` — every
    /// create takes the entity's name and no identifier at all — and the ARN built around it
    /// is the `…Identifier` every later call on the entity takes, so that ARN is the
    /// resource's physical id. Which entity it is travels with the variant
    /// ([`network_security_manager::Entity`]).
    NetworkSecurityManagerEntity(network_security_manager::Entity),
    /// `AWS::NetworkManager::{GlobalNetwork,Site,Device,Link,Connection,LinkAssociation,\
    /// TransitGatewayRegistration,CustomerGatewayAssociation}`: the global network AWS Network
    /// Manager's own `CreateGlobalNetwork` makes, the site, device, link and connection its
    /// matching `Create…` makes inside one, and the three BINDINGS `AssociateLink`,
    /// `RegisterTransitGateway` and `AssociateCustomerGateway` make over them — each
    /// reconfigured by the `Update…` that service publishes for it, where it publishes one, and
    /// removed by its own delete. That service MINTS the id of each object (a global network's
    /// `Id`, a site's, device's, link's and connection's `…Id`), and every call about one
    /// inside a global network names that network beside it, so the resource's physical id is
    /// the type's published primary identifier: the minted id for a global network, that id
    /// paired with the network for the four objects in it, and what the declaration itself
    /// states for a binding, which that service mints nothing for. Which type it is travels
    /// with the variant ([`network_manager::Resource`]).
    NetworkManagerResource(network_manager::Resource),
    /// `AWS::CustomerProfiles::Domain`: the customer-data domain Amazon Connect Customer
    /// Profiles' own `CreateDomain` makes under the name the template states, `UpdateDomain`
    /// reconfigures and `DeleteDomain` removes. The name IS the handle every call on a domain
    /// takes — it is the `@httpLabel` of each of those operations — so it is the physical id
    /// the naming rules already compute for the type, and the values the type publishes (the
    /// two instants that service recorded, the status of its rule-based matching configuration
    /// and the usage statistics it counts) are read off its own report of the domain.
    CustomerProfilesDomain,
    /// `AWS::Cases::Domain`, `AWS::Cases::Template`, `AWS::Cases::Case` and
    /// `AWS::Cases::RelatedItem`: the case domain Amazon Connect Cases' own `CreateDomain`
    /// makes, the template `CreateTemplate` makes in it, the case `CreateCase` makes from
    /// that template and the item `CreateRelatedItem` associates with that case. That
    /// service MINTS the ARN of each — every create takes the identifiers of the resources
    /// ABOVE it and no identifier of its own — and that ARN is the type's primary identifier
    /// and what its `Ref` returns, so it is the resource's physical id, with the identifiers
    /// every later call takes read back off it. Which resource it is travels with the
    /// variant ([`cases_resources::Resource`]).
    CasesResource(cases_resources::Resource),
    /// `AWS::NeptuneGraph::Graph`: the Neptune Analytics graph that service's own
    /// `CreateGraph` makes under the name the template states, `UpdateGraph` reconfigures and
    /// `DeleteGraph` removes. That service MINTS the `id` the type publishes
    /// (`^g-[a-z0-9]{10}$`) — the `graphIdentifier` every call on a graph takes — so it is
    /// read off that create's own answer and is the identity a `Ref` resolves to; both of
    /// those lifecycle changes leave the graph coming up, so the resource's creation and its
    /// deletion are each held open on that service's own report of the graph.
    NeptuneGraphGraph,
    /// `AWS::NeptuneGraph::GraphSnapshot`: the snapshot OF such a graph that service's own
    /// `CreateGraphSnapshot` takes under the name the template states and
    /// `DeleteGraphSnapshot` removes. That service MINTS the `id` the type publishes
    /// (`^gs-[a-z0-9]{10}$`), which is the identity a `Ref` resolves to, and publishes no call
    /// that changes a snapshot that exists — so a changed declaration replaces it.
    NeptuneGraphGraphSnapshot,
    /// `AWS::RedshiftServerless::Namespace`: the collection of databases and users Amazon
    /// Redshift Serverless' own `CreateNamespace` makes under the name the template states,
    /// `UpdateNamespace` reconfigures and `DeleteNamespace` removes. That name IS the handle
    /// every call of that service on a namespace takes, so it is the physical id the naming
    /// rules already compute for the type, and the values the type publishes — the id and ARN
    /// that service minted, the secret ARN of its managed credentials, the instant it recorded
    /// and the status it reports — are read off its own answer ([`redshift_serverless`]).
    RedshiftServerlessNamespace,
    /// `AWS::RedshiftServerless::Workgroup`: the compute such a namespace serves its databases
    /// through, which that service's own `CreateWorkgroup` makes under the name the template
    /// states, `UpdateWorkgroup` reconfigures and `DeleteWorkgroup` removes. The name is the
    /// handle every call on a workgroup takes, and the create leaves the workgroup `CREATING` —
    /// in which it serves no connection and publishes no reachable endpoint — so the resource's
    /// creation is held open on that service's own report of it.
    RedshiftServerlessWorkgroup,
    /// `AWS::RedshiftServerless::Snapshot`: the backup of such a namespace that service's own
    /// `CreateSnapshot` takes under the name the template states and `DeleteSnapshot` removes.
    /// The create leaves the snapshot `CREATING`, in which there is nothing to restore from, so
    /// the resource's creation is held open the same way; that service's `UpdateSnapshot` is not
    /// served here, so a declaration restating the retention replaces the snapshot
    /// ([`super::template::replacement_properties`]).
    RedshiftServerlessSnapshot,
    /// `AWS::AppIntegrations::DataIntegration`: the data integration Amazon AppIntegrations'
    /// own `CreateDataIntegration` makes out of the name, the KMS key and the source URI the
    /// declaration states, `UpdateDataIntegration` renames and re-describes and
    /// `DeleteDataIntegration` removes. That service MINTS the `Id` — the create takes no
    /// identifier at all — and the `Arn` built around it is the type's primary identifier and
    /// one of the two forms every later call's `Identifier` takes, so that ARN is the
    /// resource's physical id ([`appintegrations_data_integrations`]).
    AppIntegrationsDataIntegration,
    /// `AWS::AppIntegrations::Application` and `AWS::AppIntegrations::EventIntegration`: the
    /// application Amazon AppIntegrations' own `CreateApplication` makes out of the name, the
    /// namespace and the source configuration a declaration states, and the event integration its
    /// `CreateEventIntegration` makes out of the EventBridge bus and the event filter one states.
    /// That service MINTS an application's `Arn` — the create takes no identifier at all — and
    /// that ARN is the type's primary identifier and the `Arn` every later call takes, while an
    /// event integration is addressed by its own NAME, which is the physical id the naming rules
    /// already compute for that type. Which of the two a resource is travels with the variant
    /// ([`appintegrations_resources::Resource`]), the two being the same shape of resource in that
    /// service's own API.
    AppIntegrationsResource(appintegrations_resources::Resource),
    /// `AWS::AppFlow::ConnectorProfile`: the instance of a connector Amazon AppFlow's own
    /// `CreateConnectorProfile` makes under the name the template states,
    /// `UpdateConnectorProfile` re-configures and `DeleteConnectorProfile` removes. That name IS
    /// the handle every call of that service on a profile takes, so it is the physical id the
    /// naming rules already compute for the type, and the two values the type publishes — the
    /// ARN that service minted and the handle it holds the profile's credentials under — are
    /// read off its own report of the profile ([`appflow_connector_profiles`]).
    AppFlowConnectorProfile,
    /// `AWS::AppFlow::Flow`: the data transfer Amazon AppFlow's own `CreateFlow` defines under
    /// the name the template states, `UpdateFlow` re-defines, `StartFlow` and `StopFlow` move
    /// the status of and `DeleteFlow` removes. That name IS the handle every call of that
    /// service on a flow takes, so it is the physical id the naming rules already compute for
    /// the type, and the one value the type publishes — the ARN that service minted for the
    /// flow — is read off its own answer ([`appflow_flows`]).
    AppFlowFlow,
    /// `AWS::AppFlow::Connector`: the custom connector Amazon AppFlow's own `RegisterConnector`
    /// registers under the label the template states, `UpdateConnectorRegistration` re-points at
    /// another Lambda and `UnregisterConnector` takes away. That label IS the handle every call
    /// of that service on a registration takes, so it is the physical id the naming rules compute
    /// for the type from the property it states the label in, and the one value the type
    /// publishes — the ARN that service minted for the registration — is read off its own answer
    /// ([`appflow_connectors`]).
    AppFlowConnector,
    /// `AWS::BackupGateway::Hypervisor`: the on-premises hypervisor Backup Gateway's own
    /// `ImportHypervisorConfiguration` connects to, `UpdateHypervisor` reconfigures and
    /// `DeleteHypervisor` removes. That service MINTS the `HypervisorArn` — the import takes no
    /// identifier at all — so the ARN it answered is the resource's physical id, and it is the
    /// `ServerArn` every later call on a hypervisor takes
    /// ([`backup_gateway_hypervisors`]).
    BackupGatewayHypervisor,
    /// `AWS::MediaConvert::CertificateAssociation`: the trust between an AWS Certificate
    /// Manager certificate and the account's MediaConvert service, which that service's own
    /// `AssociateCertificate` makes and `DisassociateCertificate` takes away. The resource IS
    /// the certificate it trusts — neither call takes an identifier of its own — so the
    /// declared `Arn` is the physical id the naming rules already compute for the type, and
    /// the association is read back through the resources Certificate Manager reports as using
    /// the certificate ([`mediaconvert_certificates`]).
    MediaConvertCertificateAssociation,
    /// `AWS::LakeFormation::Permissions` and `AWS::LakeFormation::PrincipalPermissions`: ONE
    /// grant of Lake Formation permissions, which that service's own `GrantPermissions`
    /// records for the principal and the Data Catalog resource the declaration names and
    /// `RevokePermissions` takes away again. A grant declares no name of its own: what
    /// identifies it is the pair it binds, which is what each type's `Ref` returns
    /// ([`lake_formation_permissions`]). Which of the two types the declaration is travels
    /// with the variant, the spelling of the declaration being all that differs between them
    /// ([`lake_formation_permissions::Grant`]).
    LakeFormationPermissions(lake_formation_permissions::Grant),
    /// `AWS::LakeFormation::DataCellsFilter`: ONE cell-level filter on a Data Catalog table,
    /// which that service's own `CreateDataCellsFilter` records and
    /// `DeleteDataCellsFilter` removes. A filter is a resource OF the table: every call
    /// about one addresses it by the catalog, the database, the table and the filter's own
    /// name, which is what the type's `Ref` returns
    /// ([`lake_formation_data_cells_filters`]).
    LakeFormationDataCellsFilter,
    /// `AWS::EC2::ClientVpnEndpoint`: the Client VPN endpoint Amazon EC2's own
    /// `CreateClientVpnEndpoint` makes out of the client address range, the certificates and
    /// the authentication options the declaration states, and `DeleteClientVpnEndpoint`
    /// removes. That service MINTS the `cvpn-endpoint-…` id the type's `Ref` returns — the
    /// create takes no identifier at all — so the id it answered is the resource's physical
    /// id and the handle every later Client VPN call takes ([`client_vpn`]).
    Ec2ClientVpnEndpoint,
    /// `AWS::EC2::ClientVpnAuthorizationRule`: ONE ingress authorization rule of such an
    /// endpoint, which `AuthorizeClientVpnIngress` grants and `RevokeClientVpnIngress`
    /// revokes. A rule is no entity of EC2's own and carries no identifier: what identifies
    /// it is the endpoint it is on and the network it grants, which is what the type's `Ref`
    /// returns. The authorize leaves it `authorizing`, granting nothing yet, so the
    /// resource's creation is held open until that service reports it `active`.
    Ec2ClientVpnAuthorizationRule,
    /// `AWS::EC2::EnclaveCertificateIamRoleAssociation`: the access between an AWS Certificate
    /// Manager certificate and the IAM role an ACM for Nitro Enclaves application runs as,
    /// which Amazon EC2's own `AssociateEnclaveCertificateIamRole` grants and
    /// `DisassociateEnclaveCertificateIamRole` takes away. The association is no entity of that
    /// service's own and carries no identifier: what identifies it is the pair it binds, which
    /// is what the type's `Ref` returns, and the bucket, object key and encryption key the
    /// uploaded certificate bundle lives under are read off the call's own answer
    /// ([`enclave_certificate_associations`]).
    Ec2EnclaveCertificateIamRoleAssociation,
    /// `AWS::Rekognition::Collection`: the face collection Amazon Rekognition's own
    /// `CreateCollection` makes under the `CollectionId` the template states and
    /// `DeleteCollection` removes. That id is the resource's physical id — every call on a
    /// collection takes it and the type's `Ref` returns it — and the ARN that service reports
    /// for the collection is its one published attribute
    /// ([`rekognition_resources`]).
    RekognitionCollection,
    /// `AWS::Rekognition::Project`: the Custom Labels project that service's own
    /// `CreateProject` makes under the `ProjectName` the template states and `DeleteProject`
    /// removes. The name is the physical id, while the `ProjectArn` that create answers with
    /// carries a numeric segment Rekognition assigns, so the ARN the resource publishes is the
    /// one it reported; the delete is asynchronous, so the resource's deletion is held open
    /// until that service no longer reports the project.
    RekognitionProject,
    /// `AWS::Rekognition::Dataset`: the training or test dataset OF such a project, which that
    /// service's own `CreateDataset` makes and `DeleteDataset` removes. A dataset declares no
    /// name of its own: Rekognition MINTS the `DatasetArn` the type's `Ref` returns, so it is
    /// the resource's physical id. Both of its lifecycle changes are asynchronous, so the
    /// resource's creation and its deletion are each held open on that service's own report of
    /// the dataset.
    RekognitionDataset,
    /// `AWS::VpcLattice::ServiceNetwork`: the service network Amazon VPC Lattice's own
    /// `CreateServiceNetwork` makes under the name the template states, `UpdateServiceNetwork`
    /// re-authenticates and `DeleteServiceNetwork` removes. That service MINTS the `sn-…` id
    /// and the ARN built around it, and the type's `Ref` returns that ARN — one of the two
    /// forms every call on a network takes — so the ARN it answered is the resource's physical
    /// id ([`vpc_lattice`]).
    VpcLatticeServiceNetwork,
    /// `AWS::VpcLattice::AccessLogSubscription`: the access-log delivery that service's own
    /// `CreateAccessLogSubscription` sets up from such a network (or a service) to a CloudWatch
    /// Logs log group, a Firehose delivery stream or an Amazon S3 bucket,
    /// `UpdateAccessLogSubscription` re-points and `DeleteAccessLogSubscription` removes. That
    /// create takes no identifier at all and answers the `als-…` id it drew with its ARN,
    /// which the type's `Ref` returns, so that ARN is the resource's physical id. A destination
    /// the owning service does not hold is ITS refusal — a 404 `ResourceNotFoundException`,
    /// which the resource reports in the provider envelope under the `NotFound` handler class.
    VpcLatticeAccessLogSubscription,
    /// `AWS::VpcLattice::ResourceGateway`, `::ResourceConfiguration`,
    /// `::ServiceNetworkResourceAssociation` and `::ServiceNetworkVpcAssociation`: the
    /// RESOURCE-ACCESS estate of that same control plane, beside the two types above. Each is
    /// made by that service's own `Create…` and removed by its own `Delete…`, and each create
    /// MINTS the resource's identity — the id it drew and the ARN built around it — so the ARN
    /// it answered is the resource's physical id and the handle every later call takes
    /// ([`vpc_lattice_resources`]). Which of the four the declaration is travels with the
    /// variant, the four sharing one set of arms ([`vpc_lattice_resources::Resource`]).
    VpcLatticeResource(vpc_lattice_resources::Resource),
    /// One of the Amazon Lex V2 types [`lex_bots`] creates in that service's model-building
    /// plane: the bot, the immutable VERSION of one, the ALIAS that points at a version, and
    /// the resource-based POLICY attached to a bot or an alias. Each create MINTS what the
    /// resource is published under — the `botId` or the `botAliasId` Amazon Lex drew, the
    /// number it assigned the version, or the revision it opened a policy at — so what the
    /// stack publishes for one is what that service's own reads resolve. Which of them it is
    /// travels with the variant, the four sharing one set of arms ([`lex_bots::Kind`]).
    LexBot(lex_bots::Kind),
    /// `AWS::AccessAnalyzer::Analyzer` and `AWS::AccessAnalyzer::ArchiveRule`: the analyzer IAM
    /// Access Analyzer's own `CreateAnalyzer` records under the name the template states,
    /// `UpdateAnalyzer` reconfigures and `DeleteAnalyzer` removes, and the archive rule of one
    /// its `CreateArchiveRule` adds, `UpdateArchiveRule` restates and `DeleteArchiveRule`
    /// removes. Every call of that service on either resource addresses it by the analyzer's
    /// NAME — and a rule by that name and its own — so the identity the naming rules compute is
    /// the one the resource really has, and what the create reports back is the ARN that service
    /// recorded beside the instants it keeps for a rule ([`access_analyzer`]). Which of the two
    /// the declaration is travels with the variant, the two sharing one set of arms
    /// ([`access_analyzer::Resource`]).
    AccessAnalyzerResource(access_analyzer::Resource),
    /// One of the four Amazon Personalize types [`personalize_resources`] creates in that
    /// service's control plane: the DATASET GROUP every other one belongs to, the SCHEMA a
    /// dataset's records are read against, a typed DATASET of a group and the EVENT TRACKER a
    /// client puts incremental events through. Each is made by that service's own `Create…`
    /// and removed by its own `Delete…`, and each create MINTS the ARN the type's `Ref`
    /// returns — the one handle every later call on the resource takes — so the ARN it
    /// answered is the resource's physical id. Which of the four the declaration is travels
    /// with the variant, the four sharing one set of arms ([`personalize_resources::Entity`]).
    PersonalizeResource(personalize_resources::Entity),
    /// One of the six NAMED Amazon Location Service resources [`location_resources`] creates
    /// in that service's control plane: the geofence collection, the map, the place index, the
    /// route calculator, the tracker and the API key. Each is made by that service's own
    /// `Create…` under the name the declaration states — which is the resource's physical id
    /// and what every later call of that service takes — and removed by its own `Delete…`;
    /// what the create ANSWERS is the ARN that service built and the instant it recorded the
    /// resource at, which reach the resource as its attributes. Which of the six the
    /// declaration is travels with the variant, the six sharing one set of arms
    /// ([`location_resources::Resource`]).
    LocationResource(location_resources::Resource),
    /// `AWS::Location::TrackerConsumer`: the ASSOCIATION between a tracker and a geofence
    /// collection, which that service's own `AssociateTrackerConsumer` makes and
    /// `DisassociateTrackerConsumer` removes. It declares no resource of its own, so its
    /// identity is the pair it binds and nothing of the call's answer replaces it
    /// ([`location_resources::associate_tracker_consumer`]).
    LocationTrackerConsumer,
    /// `AWS::RAM::ResourceShare`: the resource share AWS Resource Access Manager's own
    /// `CreateResourceShare` creates, `UpdateResourceShare` reconfigures and
    /// `DeleteResourceShare` removes, addressed by the ARN that service minted for it
    /// ([`ram_resource_sharing`]).
    RamResourceShare,
    /// `AWS::RAM::Permission`: the CUSTOMER MANAGED permission that service's own
    /// `CreatePermission` mints, `CreatePermissionVersion` writes a new default version of and
    /// `DeletePermission` removes, addressed by the `permission/<name>` ARN it built.
    RamPermission,
    /// `AWS::RAM::PermissionAssociation`: the ATTACHMENT of one managed permission to one
    /// resource share, which that service's own `AssociateResourceSharePermission` makes and
    /// `DisassociateResourceSharePermission` removes. It declares no resource of its own, so
    /// its identity is the pair it binds and nothing of the call's answer replaces it.
    RamPermissionAssociation,
    /// `AWS::ServiceCatalog::Portfolio`: the portfolio AWS Service Catalog's own
    /// `CreatePortfolio` makes, `UpdatePortfolio` reconfigures and re-tags and
    /// `DeletePortfolio` removes. That service MINTS the `port-…` id — the create takes no
    /// identifier at all — so the id it answered is the resource's physical id and the handle
    /// every later call on a portfolio takes ([`service_catalog`]).
    ServiceCatalogPortfolio,
    /// `AWS::ServiceCatalog::CloudFormationProduct`: the product that service's own
    /// `CreateProduct` makes together with its first version, `UpdateProduct` reconfigures and
    /// `DeleteProduct` removes. Its `prod-…` id is that service's to mint the same way, and
    /// what the create ANSWERS beside it — the product's name and the id and name of the
    /// version it minted — reaches the resource as its attributes.
    ServiceCatalogProduct,
    /// `AWS::ServiceCatalog::PortfolioProductAssociation`: the MEMBERSHIP of a product in a
    /// portfolio, which that service's own `AssociateProductWithPortfolio` makes and
    /// `DisassociateProductFromPortfolio` removes. It declares no resource of its own, so its
    /// identity is the pair it binds and nothing of the call's answer replaces it.
    ServiceCatalogPortfolioProductAssociation,
    /// The five `AWS::ServiceCatalog::*Constraint` types: ONE constraint of that service's,
    /// which `CreateConstraint` makes under the `cons-…` id it minted, `UpdateConstraint`
    /// re-parameterises and `DeleteConstraint` removes. Which of the five the declaration is
    /// travels with the variant, since all five share one set of arms and differ only in the
    /// `ConstraintType` and the `Parameters` document the call carries
    /// ([`service_catalog_constraints::Kind`]).
    ServiceCatalogConstraint(service_catalog_constraints::Kind),
    /// `AWS::ServiceCatalog::ServiceAction`: the self-service action that service's own
    /// `CreateServiceAction` makes under the `act-…` id it minted, `UpdateServiceAction`
    /// re-defines and `DeleteServiceAction` removes ([`service_catalog_service_actions`]).
    ServiceCatalogServiceAction,
    /// `AWS::ServiceCatalog::ServiceActionAssociation`: the BINDING of one such action to one
    /// product version, which `AssociateServiceActionWithProvisioningArtifact` makes and
    /// `DisassociateServiceActionFromProvisioningArtifact` removes. It declares no resource of
    /// its own, so its identity is the triple it binds.
    ServiceCatalogServiceActionAssociation,
    /// One of the four Amazon Transcribe CUSTOM-INPUT types [`transcribe_resources`] creates
    /// in that service: the custom vocabulary, the medical custom vocabulary, the vocabulary
    /// filter and the Call Analytics category. Each is made by that service's own `Create…`,
    /// changed by its own `Update…` and removed by its own `Delete…`, and none of those
    /// creates mints an identifier — every one of them takes the NAME the declaration states
    /// — so what the stack publishes for one is the ARN built around that name. Which of the
    /// four the declaration is travels with the variant, the four sharing one set of arms
    /// ([`transcribe_resources::Resource`]).
    TranscribeResource(transcribe_resources::Resource),
    /// One of the two Amazon Translate types [`translate_resources`] creates in that service:
    /// the parallel data resource and the custom terminology. Each is made by that service's
    /// own create — `CreateParallelData` and `ImportTerminology` — read back by its own `Get…`
    /// and removed by its own `Delete…`, and both take the NAME the declaration states rather
    /// than minting an identifier, so what the stack publishes for one is the ARN that service
    /// reports for it. Which of the two the declaration is travels with the variant, the two
    /// sharing one set of arms ([`translate_resources::Resource`]).
    TranslateResource(translate_resources::Resource),
    /// `AWS::Comprehend::DocumentClassifier`: the custom document classifier
    /// [`comprehend_document_classifier`] trains in Amazon Comprehend itself, made by that
    /// service's own `CreateDocumentClassifier`, read back by `DescribeDocumentClassifier` and
    /// removed by `DeleteDocumentClassifier`. That service mints no identifier for one — the
    /// create takes the NAME, and the version name, the declaration states — so what the stack
    /// publishes for one is the ARN that create answered, which every later call on the
    /// classifier takes. Its creation is held open until that service reports the model trained,
    /// and its deletion until that service no longer holds it.
    ComprehendDocumentClassifier,
    /// One of the three `AWS::ResourceExplorer2::*` types [`resource_explorer`] creates in
    /// Amazon Web Services Resource Explorer: the Region's INDEX, which `CreateIndex` turns the
    /// service on with and `UpdateIndexType` promotes, one VIEW of that index, which
    /// `CreateView` makes and `UpdateView` changes, and the Region's DEFAULT-VIEW ASSOCIATION,
    /// which `AssociateDefaultView` MOVES rather than creates. That service MINTS the index's
    /// `Arn` and the view's `ViewArn` — each what the type's `Ref` returns and the handle every
    /// later call on the resource takes — while an association publishes the PRINCIPAL the view
    /// is the default for. Which of the three the declaration is travels with the variant, the
    /// three sharing one set of arms ([`resource_explorer::Resource`]).
    ResourceExplorer(resource_explorer::Resource),
    /// One of the three `AWS::LicenseManager::*` types [`license_manager`] creates in AWS
    /// License Manager: the license CONFIGURATION, which `CreateLicenseConfiguration` makes and
    /// `UpdateLicenseConfiguration` changes, the LICENSE itself, which `CreateLicense` issues,
    /// and the GRANT that shares one license's entitlements with another principal, which
    /// `CreateGrant` makes. That service MINTS all three identities — a
    /// `LicenseConfigurationArn`, a `LicenseArn` and a `GrantArn`, each what the type's `Ref`
    /// returns and the handle every later call on the resource takes — and the two versioned
    /// records publish the version it holds them at beside it. Which of the three the
    /// declaration is travels with the variant, the three sharing one set of arms
    /// ([`license_manager::Resource`]).
    LicenseManagerResource(license_manager::Resource),
    /// One of the two `AWS::Deadline::*` types [`deadline_resources`] creates in AWS Deadline
    /// Cloud's usage-based licensing plane: the LICENCE ENDPOINT, which `CreateLicenseEndpoint`
    /// stands up in the VPC the declaration names and `DeleteLicenseEndpoint` takes away, and
    /// the METERED PRODUCT, which `PutMeteredProduct` binds to one such endpoint and
    /// `DeleteMeteredProduct` unbinds. That service MINTS the endpoint's `licenseEndpointId` —
    /// what that type's `Ref` returns and the label every later call on an endpoint binds — so
    /// the id it answered is the resource's physical id, while a metered product is identified
    /// by the PAIR its own declaration states, neither of its calls taking or minting an
    /// identifier. The endpoint's create answers it `CREATE_IN_PROGRESS`, so the resource is
    /// held open until that service reports it `READY`, and its delete leaves it
    /// `DELETE_IN_PROGRESS` until the take-down is through. Which of the two the declaration is
    /// travels with the variant, the two sharing one set of arms
    /// ([`deadline_resources::Resource`]).
    DeadlineResource(deadline_resources::Resource),
    /// One of the four `AWS::APIPortal::*` types [`apiportal_resources`] creates in API Portal's
    /// own control plane: the PRODUCT, which `CreateProduct` makes and `UpdateProduct` changes,
    /// one PAGE of it, which `CreateProductPage` makes under that product, the PORTAL that
    /// publishes the products it includes, which `CreatePortal` makes and `UpdatePortal` changes,
    /// and the SHARING POLICY, which `PutProductSharingPolicy` puts on a product. That service
    /// MINTS the first three identities — a `productArn`, a `productPageArn` and a `portalArn`,
    /// each what the type's `Ref` returns, with the id inside it beside it — while a sharing
    /// policy is identified by the product it is on, its put minting nothing. Which of the four
    /// the declaration is travels with the variant, the four sharing one set of arms
    /// ([`apiportal_resources::Resource`]).
    ApiPortalResource(apiportal_resources::Resource),
}

// ---------------------------------------------------------------------------
// Amazon Data Firehose: AWS::KinesisFirehose::DeliveryStream
// ---------------------------------------------------------------------------

#[cfg(test)]
// The per-type provisioning arms, grouped by the services that own the resources: each file
// holds the create, update, delete, read and drift arms of one group of types, and the enum
// above dispatches to them. Re-exported into this module, which is the one path every caller
// of an arm uses.
mod tests;
mod config_recording;
/// The Amazon CloudWatch alarm arms: visible to the rest of this service's state because
/// the type's own NAME lives here, beside the arms that provision it.
pub(in crate::state) mod cloudwatch_alarms;
pub(in crate::state) mod cloudwatch_composite_alarms;
/// The Amazon ECS SERVICE arms, beside the cluster arms [`application_services`] holds for
/// the same owning service.
mod ecs_services;
/// The Amazon ECS CAPACITY PROVIDER arms, beside the cluster and service arms the same owning
/// service has: visible to the rest of this service's state because the type's own NAME lives
/// here, beside the arms that provision it.
pub(in crate::state) mod ecs_capacity_providers;
/// The Amazon ECS CLUSTER CAPACITY PROVIDER ASSOCIATION arms: the configuration an
/// `AWS::ECS::ClusterCapacityProviderAssociations` declares between a cluster and the providers
/// that run its tasks. Visible to the rest of this service's state because the type's own NAME
/// and the property its identity IS live here, beside the arms that apply it.
pub(in crate::state) mod ecs_cluster_capacity_providers;
/// The Amazon ECS TASK SET arms: the task set an `AWS::ECS::TaskSet` creates in a service whose
/// deployment controller is not the ECS scheduler, and the promotion of one an
/// `AWS::ECS::PrimaryTaskSet` declares. Visible to the rest of this service's state because the
/// type NAMES and the identities they are known by live here, beside the arms that provision
/// them.
pub(in crate::state) mod ecs_task_sets;
mod event_pipes;
/// The Amazon EventBridge EVENT BUS arms: the bus an `AWS::Events::EventBus` declares, which
/// the rules, policies and rule targets of the same stack resolve by name, and the grant an
/// `AWS::Events::EventBusPolicy` installs on one.
mod event_buses;
/// The Amazon EventBridge CONNECTION and API DESTINATION arms: the authorization an
/// `AWS::Events::Connection` declares and the HTTP endpoint an `AWS::Events::ApiDestination`
/// invokes through one.
mod event_connections;
/// The Amazon EventBridge GLOBAL ENDPOINT arms: the pair of event buses an
/// `AWS::Events::Endpoint` publishes behind one address.
mod event_endpoints;
mod bedrock_guardrails;
/// The arms of the rest of Amazon Bedrock's OWN control plane: a guardrail's immutable
/// VERSION, the account-level ENFORCED guardrail configuration, a RESOURCE POLICY, an
/// AUTOMATED REASONING POLICY, a VERSION of one and an INTELLIGENT PROMPT ROUTER, each created
/// in that control plane by its own API so the handle the stack publishes is one that service
/// answers for.
mod bedrock_control_plane;
mod bedrock_knowledge_bases;
/// The Amazon Bedrock DATA SOURCE arms: the data source an `AWS::Bedrock::DataSource` attaches
/// to one of those knowledge bases, created in the build-time control plane that owns it so the
/// data source the stack reports created is the one `ListDataSources` finds and `GetDataSource`
/// resolves.
mod bedrock_data_sources;
/// The Amazon Bedrock FLOW arms: the flow an `AWS::Bedrock::Flow` declares, created in the
/// build-time control plane that owns it so the handles the stack publishes resolve — for
/// that plane's own reads and for the runtime plane that INVOKES the flow.
mod bedrock_flows;
/// The Amazon Bedrock PROMPT LIBRARY arms: the prompt an `AWS::Bedrock::Prompt` declares and the
/// immutable version an `AWS::Bedrock::PromptVersion` cuts, created in the build-time control
/// plane that owns them so the handles the stack publishes resolve — for that plane's own reads
/// and for every invocation addressed to a prompt.
mod bedrock_prompts;
/// The Amazon Bedrock RETRIEVAL INSTRUCTION arms: the instruction an
/// `AWS::Bedrock::RetrievalInstruction` declares, created in the build-time control plane that
/// owns it so the id the stack publishes resolves — for that plane's own reads and for every
/// agentic retrieval that names the instruction.
mod bedrock_retrieval_instructions;
/// The arms of the resources OF a flow: the version an `AWS::Bedrock::FlowVersion` cuts and the
/// alias an `AWS::Bedrock::FlowAlias` points at one, created in the same build-time control
/// plane so the alias the stack publishes is one the runtime plane's `InvokeFlow` resolves.
mod bedrock_flow_versions;
/// The Amazon Bedrock SESSION arms: the session an `AWS::Bedrock::Session` declares, minted in
/// the Bedrock Agent RUNTIME plane that owns it so the identity the stack publishes is one
/// that service answers for — for its own reads of the session and for every invocation that
/// stores a checkpoint in it.
mod bedrock_sessions;
/// The Amazon Bedrock APPLICATION INFERENCE PROFILE arms: the profile an
/// `AWS::Bedrock::ApplicationInferenceProfile` declares, created in Amazon Bedrock's own
/// control plane so the ARN the stack publishes is one that service answers for — for its own
/// read of the profile and for every invocation addressed to it.
mod bedrock_inference_profiles;
/// The Amazon SageMaker AI types a stack declares beside the model registry's: the model,
/// the notebook instance and the lifecycle configuration one of those runs. Visible to the
/// rest of this service's state because the type NAMES it owns are what the naming rules and
/// the return-value catalogue key their entries for those types by.
pub(crate) mod sagemaker_resources;
mod braket_spending_limits;
/// The Amazon Web Services Agent Registry CONTROL-plane arms: the registry an
/// `AWS::AgentRegistry::Registry` declares and the record inside one an
/// `AWS::AgentRegistry::RegistryRecord` declares, each created in the service that owns it so a
/// client's own `GetRegistry`, `ListRegistries`, `GetRegistryRecord` and `ListRegistryRecords`
/// resolve the ARNs the stack publishes. Visible to the rest of this service's state because
/// the type NAMES, the ARN forms and the attributes it owns are what the naming rules, the
/// return-value catalogue and the recognised-type catalogue key their entries for those types
/// by.
pub(in crate::state) mod agent_registry_resources;
pub(in crate::state) use agent_registry_resources::*;
/// The Amazon Web Services DevOps Agent CONTROL-plane arms: the agent space an
/// `AWS::DevOpsAgent::AgentSpace` declares, the service association an
/// `AWS::DevOpsAgent::Association` declares inside one, and the private connection an
/// `AWS::DevOpsAgent::PrivateConnection` declares — each created in the service that owns it so
/// a client's own `GetAgentSpace`, `ListAgentSpaces`, `GetAssociation`, `ListAssociations`,
/// `DescribePrivateConnection` and `ListPrivateConnections` resolve the identities the stack
/// publishes. Visible to the rest of this service's state because the type NAMES, the ARN forms
/// and the attributes it owns are what the naming rules, the return-value catalogue and the
/// recognised-type catalogue key their entries for those types by.
pub(in crate::state) mod devops_agent_resources;
pub(in crate::state) use devops_agent_resources::*;
/// The Amazon Managed Service for Prometheus arms: the workspace an `AWS::APS::Workspace`
/// declares and the anomaly detector, the resource policy and the rule groups namespace that
/// live on one, each created in the service that owns it so a client's own `DescribeWorkspace`,
/// `DescribeAnomalyDetector`, `DescribeResourcePolicy` and `DescribeRuleGroupsNamespace` resolve
/// the identities the stack publishes and the metrics plane really serves the workspace.
/// Visible to the rest of this service's state because the properties it reads and the reading
/// of a workspace ARN are what the naming rules and the return-value catalogue key their entries
/// for those types by.
pub(crate) mod aps_resources;
/// The Amazon Polly pronunciation lexicon an `AWS::Polly::Lexicon` declares: the one type of
/// that service a template deploys, stored under the name the declaration states.
mod polly_lexicons;
/// The Amazon CloudWatch investigations INVESTIGATION GROUP arms: the group an
/// `AWS::AIOps::InvestigationGroup` declares, created in the service that owns it so a
/// client's own `GetInvestigationGroup` and `ListInvestigationGroups` resolve the ARN the
/// stack publishes and the role, configuration, tags and resource policy it declared are
/// really in force.
mod aiops_investigation_groups;
/// The AWS Systems Manager Quick Setup CONFIGURATION MANAGER arms: the manager an
/// `AWS::SSMQuickSetup::ConfigurationManager` declares, created in the service that owns it so
/// a client's own `GetConfigurationManager` and `ListConfigurationManagers` resolve the ARN the
/// stack publishes and the definitions it declared are really deployed.
mod ssm_quicksetup_configuration_managers;
/// The AWS IoT Core Device Advisor SUITE DEFINITION arms: the test suite an
/// `AWS::IoTCoreDeviceAdvisor::SuiteDefinition` declares, recorded in the service that owns it
/// so a client's own reads — and a suite run started against it — resolve the id the stack
/// publishes.
mod iot_core_device_advisor_suite_definitions;
mod iotsitewise_asset_models;
/// The Billing and Cost Management Dashboards arms: the dashboard an `AWS::BCM::Dashboard`
/// declares and the scheduled report an `AWS::BCM::ScheduledReport` declares, created in the
/// service that owns them so a client's own reads — and an execution of the report — resolve
/// the ARNs the stack publishes.
mod bcm_dashboards;
/// The CloudWatch Application Signals arms: the service level objective, the account's
/// grouping configuration and the dynamic instrumentation point a template declares there,
/// created in the service that owns them so a client's own reads — and the SDKs that fetch an
/// instrumentation configuration — resolve what the stack publishes.
mod application_signals;
/// The Clean Rooms ML TRAINING DATASET arms: the dataset an
/// `AWS::CleanRoomsML::TrainingDataset` declares, recorded in the service that owns it so a
/// client's own reads resolve the ARN the stack publishes.
mod cleanrooms_ml_training_datasets;
/// The AMAZON DETECTIVE BEHAVIOR GRAPH arms: the graph an `AWS::Detective::Graph` declares,
/// created in the service that owns it so a client's own `ListGraphs`, `ListTagsForResource`
/// and every member call resolve the ARN the stack publishes.
mod detective_graphs;
/// The AWS GLOBAL ACCELERATOR arms: the accelerator, the listener, the endpoint group and the
/// cross-account attachment the four `AWS::GlobalAccelerator::*` types declare, each created
/// in the service that owns it so a client's own `DescribeAccelerator`, `ListListeners`,
/// `DescribeEndpointGroup` and `DescribeCrossAccountAttachment` resolve the ARN the stack
/// publishes. Visible to the rest of this service's state because the registry of recognised
/// resource types and the return-value catalogue each key an entry by these type names.
pub(in crate::state) mod global_accelerator;
/// The AMAZON CODEGURU PROFILER arms: the profiling group an
/// `AWS::CodeGuruProfiler::ProfilingGroup` declares, created in the service that owns it so a
/// client's own `DescribeProfilingGroup`, `ListProfilingGroups` and `ListTagsForResource`
/// resolve the name and the ARN the stack publishes. Visible to the rest of this service's
/// state because the model-validation stage and the replacement catalogue each key an entry for
/// a property of the type this arm provisions.
pub(in crate::state) mod codeguruprofiler_profiling_groups;
/// The AMAZON CLOUDWATCH INTERNET MONITOR arms: the monitor an `AWS::InternetMonitor::Monitor`
/// declares, created in the service that owns it so a client's own `GetMonitor`, `ListMonitors`
/// and `ListTagsForResource` resolve the name and the ARN the stack publishes. Visible to the
/// rest of this service's state because the catalogue of declarable types, the return-value
/// catalogue and the pre-deployment stage each key an entry for the type this arm provisions.
pub(in crate::state) mod internetmonitor_monitors;
/// The SECURITY HUB V2 arms: the subscription an `AWS::SecurityHub::HubV2` declares, the
/// aggregator an `AWS::SecurityHub::AggregatorV2` declares and the automation rule an
/// `AWS::SecurityHub::AutomationRuleV2` declares, each created in the service that owns it so
/// a client's own `DescribeSecurityHubV2`, `GetAggregatorV2`, `GetAutomationRuleV2` and
/// `ListAutomationRulesV2` resolve what the stack publishes.
pub(crate) mod securityhub_v2;
/// The AMAZON INSPECTOR arms: the finding filter an `AWS::InspectorV2::Filter` declares and the
/// code-security scan configuration an `AWS::InspectorV2::CodeSecurityScanConfiguration`
/// declares, each created in the service that owns it so a client's own `ListFilters`,
/// `GetCodeSecurityScanConfiguration` and `ListTagsForResource` resolve the ARN the stack
/// publishes. Visible to the rest of this service's state because the catalogue of declarable
/// types, the return-value catalogue and the pre-deployment stage each key an entry for the
/// types these arms provision.
pub(in crate::state) mod inspectorv2_resources;
/// The AWS CHATBOT CUSTOM ACTION arms: the parameterized command an
/// `AWS::Chatbot::CustomAction` declares, created in the service that owns it so a client's own
/// `ListCustomActions` and `GetCustomAction` resolve the ARN the stack publishes.
mod chatbot_custom_actions;
/// The AWS SUPPORT AUTHORIZATION SUPPORT PERMIT arms: the authorization an
/// `AWS::SupportAuthZ::SupportPermit` declares, recorded in the service that owns it so a
/// client's own `GetSupportPermit`, `ListSupportPermits` and `ListTagsForResource` resolve the
/// ARN the stack publishes.
mod supportauthz_support_permits;
/// The AWS Backup Gateway HYPERVISOR arms: the on-premises host an
/// `AWS::BackupGateway::Hypervisor` declares, imported into the service that owns it so a
/// client's own reads — and the gateway a later declaration associates with it — resolve the
/// ARN the stack publishes.
mod backup_gateway_hypervisors;
mod amplify_ui_builder;
mod amplify_apps;
mod amplify_branches;
mod mwaa_environments;
/// The Amazon Connect Customer Profiles DOMAIN arms: the customer-data domain an
/// `AWS::CustomerProfiles::Domain` declares, created in the service that owns it so a client's
/// own reads and the domain's data plane resolve the name the stack publishes.
mod customer_profiles_domains;
/// The Amazon Connect Cases arms: the case domain an `AWS::Cases::Domain` declares, the
/// template, the case and the related item beneath it, each created in the service that owns it
/// so a client's own `GetDomain`, `GetTemplate`, `GetCase` and related-item search resolve the
/// ARNs the stack publishes. Visible to the rest of this service's state because the type
/// names, the attributes each type publishes and the dispatch they key live beside the arms
/// that provision the resources.
pub(in crate::state) mod cases_resources;
/// The Recycle Bin RETENTION RULE arms: the rule an `AWS::Rbin::Rule` declares, created in the
/// service that owns it so a client's own reads resolve the identity the stack publishes.
/// Visible to the rest of this service's state because the LOCK STATE a declaration asks for
/// is read by the return-value catalogue too, beside the arms that provision the rule.
pub(in crate::state) mod rbin_rules;
/// The Amazon Kinesis Video Streams arms: the video stream an `AWS::KinesisVideo::Stream`
/// declares and the WebRTC signaling channel an `AWS::KinesisVideo::SignalingChannel` declares,
/// each created in the service that owns it so a client's own `DescribeStream` /
/// `DescribeSignalingChannel` and listings resolve the name the stack publishes. Visible to the
/// rest of this service's state because the type names and the dispatch they key live beside
/// the arms that provision the resources.
pub(in crate::state) mod kinesis_video;
/// The Managed Service for Apache Flink arms: the application an
/// `AWS::KinesisAnalyticsV2::Application` declares and the enhanced snapshot an
/// `AWS::KinesisAnalyticsV2::Snapshot` declares, each created in the service that owns it so a
/// client's own `DescribeApplication`, `StartApplication`, `CreateSnapshot` and
/// `DescribeSnapshot` resolve the name the stack publishes. Visible to the rest of this
/// service's state because the type names live beside the arms that provision the resources.
pub(in crate::state) mod kinesisanalyticsv2_applications;
/// The other Amazon Kinesis Data Streams arms: the delivery channel an `AWS::Kinesis::Channel`
/// declares, the consumer an `AWS::Kinesis::StreamConsumer` registers and the resource-based
/// policy an `AWS::Kinesis::ResourcePolicy` attaches, each created in the service that owns it so
/// a client's own `DescribeChannel`, `ListStreamConsumers` and `GetResourcePolicy` resolve the
/// identifiers the stack publishes. Visible to the rest of this service's state because the
/// attributes each type publishes, and the property one of them is identified by, live beside the
/// arms that provision them.
pub(in crate::state) mod kinesis_resources;
/// The Amazon Data Lifecycle Manager LIFECYCLE POLICY arms: the policy an
/// `AWS::DLM::LifecyclePolicy` declares, created in the service that owns it so a client's own
/// `GetLifecyclePolicy` and `GetLifecyclePolicies` resolve the identity the stack publishes.
mod dlm_lifecycle_policies;
/// The AWS HealthOmics RUN GROUP arms: the quota an `AWS::Omics::RunGroup` declares, created in
/// the service that owns it so a client's own `GetRunGroup` and `ListRunGroups` resolve the
/// identity the stack publishes and a run can be placed in it. Visible to the rest of this
/// service's state because that service's SIGNING NAME lives here, beside the first arms that
/// called it.
pub(in crate::state) mod omics_run_groups;
/// The AWS HealthOmics STORAGE and WORKFLOW arms: the reference store, the sequence store, the
/// run cache, the workflow and the workflow version an `AWS::Omics::*` declares, each created in
/// the service that owns it so a client's own `Get…` and `List…` resolve the identity the stack
/// publishes. Visible to the rest of this service's state because the type NAMES, the attributes
/// each publishes, the identity each is known by and WHICH of the five a resource is all live
/// here, beside the arms that provision them.
pub(in crate::state) mod omics_resources;
/// The AWS Network Security Manager arms: the rule, the template, the policy and the scope an
/// `AWS::NetworkSecurityManager::*` declares, created in the service that owns them so a
/// client's own `ListRules`, `ListTemplates`, `ListPolicies` and `Get…` resolve the identities
/// the stack publishes. Visible to the rest of this service's state because WHICH of the four
/// entities a resource is travels with the dispatch variant.
pub(in crate::state) mod network_security_manager;
/// The AWS Network Manager arms: the global network an `AWS::NetworkManager::GlobalNetwork`
/// declares, the site, device, link and connection declared inside one, and the three bindings
/// a template declares over them — each created in the service that owns it so a client's own
/// `DescribeGlobalNetworks`, `GetSites`, `GetDevices`, `GetLinks`, `GetConnections`,
/// `GetLinkAssociations`, `GetTransitGatewayRegistrations` and
/// `GetCustomerGatewayAssociations` resolve the identities the stack publishes. Visible to the
/// rest of this service's state because the type NAMES, the identities they are known by and
/// WHICH of the eight a resource is all live here, beside the arms that provision them.
pub(in crate::state) mod network_manager;
/// The Neptune Analytics arms: the graph an `AWS::NeptuneGraph::Graph` declares and the
/// snapshot of one an `AWS::NeptuneGraph::GraphSnapshot` declares, created in the service that
/// owns them so a client's own reads resolve the identities the stack publishes.
mod neptune_graphs;
/// The Amazon Redshift Serverless arms: the namespace an `AWS::RedshiftServerless::Namespace`
/// declares, the compute of one an `AWS::RedshiftServerless::Workgroup` declares and the backup
/// of one an `AWS::RedshiftServerless::Snapshot` declares, each created in the service that owns
/// it so a client's own `GetNamespace`, `GetWorkgroup` and `GetSnapshot` resolve the names the
/// stack publishes. Visible to the rest of this service's state because the three types' own
/// NAMES and the attributes each publishes live here, beside the arms that provision them.
pub(in crate::state) mod redshift_serverless;
/// The Amazon AppFlow CONNECTOR PROFILE arms: the instance of a connector an
/// `AWS::AppFlow::ConnectorProfile` declares, created in the service that owns it so a client's
/// own `DescribeConnectorProfiles` resolves the name the stack publishes and a flow can be
/// defined over it. Visible to the rest of this service's state because the type's own NAME and
/// the attributes it publishes live here, beside the arms that provision it.
pub(in crate::state) mod appflow_connector_profiles;
use appflow_connector_profiles::*;
/// The Amazon AppFlow FLOW arms: the data transfer an `AWS::AppFlow::Flow` declares, created in
/// the service that owns it so a client's own `DescribeFlow` resolves the name the stack
/// publishes and the flow can be run. Visible to the rest of this service's state because the
/// type's own NAME and the attribute it publishes live here, beside the arms that provision it.
pub(in crate::state) mod appflow_flows;
use appflow_flows::*;
/// The Amazon AppFlow CONNECTOR REGISTRY arms: the custom connector an `AWS::AppFlow::Connector`
/// declares, registered in the service that owns it so a client's own `DescribeConnector`
/// resolves the label the stack publishes and a connector profile can be made an instance of it.
/// Visible to the rest of this service's state because the type's own NAME, the property it
/// states its label in and the attribute it publishes live here, beside the arms that provision
/// it.
pub(in crate::state) mod appflow_connectors;
use appflow_connectors::*;
/// The Amazon AppIntegrations DATA INTEGRATION arms: the integration an
/// `AWS::AppIntegrations::DataIntegration` declares, created in the service that owns it so a
/// client's own `GetDataIntegration` and `ListDataIntegrations` resolve the identity the stack
/// publishes and an application can be associated with it. Visible to the rest of this
/// service's state because the type's own NAME and the attributes it publishes live here,
/// beside the arms that provision it.
pub(in crate::state) mod appintegrations_data_integrations;
use appintegrations_data_integrations::*;
/// The Amazon AppIntegrations APPLICATION and EVENT INTEGRATION arms: the application an
/// `AWS::AppIntegrations::Application` declares and the event integration an
/// `AWS::AppIntegrations::EventIntegration` declares, each created in the service that owns it so
/// a client's own `GetApplication` and `GetEventIntegration` resolve the identities the stack
/// publishes. Visible to the rest of this service's state because both types' own NAMES and the
/// attributes each publishes live here, beside the arms that provision them.
pub(in crate::state) mod appintegrations_resources;
use appintegrations_resources::*;
/// The AWS Glue TABLE OPTIMIZER arms: the optimizer an `AWS::Glue::TableOptimizer` declares
/// on one of the Data Catalog tables [`platform_services`] creates, which that service keys
/// by the catalog, the database, the table and the optimizer's own type together.
mod glue_table_optimizers;
/// The AMAZON S3 TARGETS an `AWS::Glue::Crawler` declares its crawler over: resolved against
/// this account's object store before the crawler [`platform_services`] creates is submitted,
/// because a target is data the declaration REFERENCES rather than anything the crawler's own
/// create brings into being.
mod glue_crawler_targets;
/// The AWS Glue TRIGGER arms: the trigger an `AWS::Glue::Trigger` declares, which is what
/// starts the jobs [`platform_services`] creates. Visible to the rest of this service's state
/// because the type's own NAME lives here, beside the arms that provision it, and the table of
/// properties a change REPLACES the resource over keys its entry by it.
pub(in crate::state) mod glue_triggers;
/// The AWS Glue CLASSIFIER arms: the classifier an `AWS::Glue::Classifier` declares, which is
/// what the crawlers [`platform_services`] creates recognise a data format with. Visible to the
/// rest of this service's state because the type's own NAME and the nested member paths its
/// declaration states the classifier's name at live here, beside the arms that provision it.
pub(in crate::state) mod glue_classifiers;
/// The AWS Glue CONNECTION arms: the connection an `AWS::Glue::Connection` declares — what a
/// crawler, a job or a session reaches a data store through — and the connection TYPE an
/// `AWS::Glue::ConnectionType` registers. Visible for the same reason.
pub(in crate::state) mod glue_connections;
/// The AWS Glue PARTITION arms: the partition an `AWS::Glue::Partition` declares on one of the
/// catalog tables [`platform_services`] creates, which that service keys by the catalog, the
/// database, the table and the partition's own values together.
pub(in crate::state) mod glue_partitions;
/// The AWS Glue SCHEMA REGISTRY arms: the registry, the schema set, the schema version and the
/// version metadata pair a stack declares in that registry.
pub(in crate::state) mod glue_schema_registry;
/// The AWS Glue DATA CATALOG ENCRYPTION arm: the one encryption configuration an
/// `AWS::Glue::DataCatalogEncryptionSettings` puts on a Data Catalog.
pub(in crate::state) mod glue_catalog_encryption;
/// The AWS Glue USER-DEFINED FUNCTION arms: the function an `AWS::Glue::UserDefinedFunction`
/// declares in one of the catalog databases [`platform_services`] creates.
pub(in crate::state) mod glue_user_defined_functions;
/// The AWS Glue DATA QUALITY and SENSITIVE-DATA arms: the ruleset an
/// `AWS::Glue::DataQualityRuleset` declares and the custom entity type an
/// `AWS::Glue::CustomEntityType` declares.
pub(in crate::state) mod glue_data_quality;
/// The AWS Glue INTEGRATION RESOURCE PROPERTY arm: the processing properties an
/// `AWS::Glue::IntegrationResourceProperty` declares for one integration resource.
pub(in crate::state) mod glue_integration_properties;
/// The AWS Glue WORKFLOW and SECURITY CONFIGURATION arms: the workflow the triggers
/// [`glue_triggers`] creates belong to, and the encryption settings the jobs and crawlers
/// [`platform_services`] creates name.
pub(in crate::state) mod glue_workflows;
/// The AWS Elemental MediaConvert CERTIFICATE ASSOCIATION arm: the trust an
/// `AWS::MediaConvert::CertificateAssociation` declares between an AWS Certificate Manager
/// certificate and the account's MediaConvert service, made in the service that owns it so
/// that service really accepts the certificate and Certificate Manager's own report names it
/// as using one.
mod mediaconvert_certificates;
/// The two LAKE FORMATION PERMISSION types' arms: the one grant an
/// `AWS::LakeFormation::Permissions` or an `AWS::LakeFormation::PrincipalPermissions`
/// declares, made in the service that owns it so a client's own `ListPermissions` reads back
/// what the stack granted. Visible to the rest of this service's state because both types'
/// own NAMES live here, beside the arms that provision them, and the return-value catalogue
/// computes each type's published identity from the same rules.
pub(in crate::state) mod lake_formation_permissions;
/// The LAKE FORMATION DATA CELLS FILTER arms: the cell-level filter an
/// `AWS::LakeFormation::DataCellsFilter` declares on one of the Data Catalog tables
/// [`platform_services`] creates, created in the service that owns it so a client's own
/// `ListDataCellsFilter` on that table reads the filter back. Visible to the rest of this
/// service's state because the type's own NAME and the properties its identity IS live here,
/// beside the arms that provision it.
pub(in crate::state) mod lake_formation_data_cells_filters;
/// The AWS Fault Injection Service TARGET ACCOUNT CONFIGURATION arms: the per-account
/// configuration an `AWS::FIS::TargetAccountConfiguration` declares on one of the experiment
/// templates [`application_services`] creates, created in the service that owns it so a
/// client's own `GetTargetAccountConfiguration` and `ListTargetAccountConfigurations` on that
/// template read the configuration back. Visible to the rest of this service's state because
/// the type's own NAME and the properties its identity IS live here, beside the arms that
/// provision it.
pub(in crate::state) mod fis_target_account_configurations;
use fis_target_account_configurations::*;
mod data_and_storage;
/// The in-place CHANGE of an `AWS::KinesisFirehose::DeliveryStream`, beside the create and
/// delete arms [`data_and_storage`] holds for the same owning service: applying a changed
/// destination declaration is one concern of its own, because Amazon Data Firehose addresses
/// a destination by the version and the id IT keeps rather than by anything the template
/// states.
mod firehose_delivery_streams;
mod iam_identities;
mod application_services;
mod platform_services;
/// The Amazon SES email IDENTITY arms, beside the configuration-set and receipt-rule arms
/// [`platform_services`] holds for the same owning service: an identity is created through
/// that service's API v2, which owns the type's properties, so its create, delete and read
/// are their own concern.
mod ses_email_identities;
/// The Amazon SES MAIL MANAGER arms: the five `AWS::SES::MailManager*` resources of that
/// control plane. Visible to the rest of this service's state because this family's own
/// resource-type names, the error code its providers re-class and the identity of the service
/// they call live beside those arms.
pub(in crate::state) mod ses_mail_manager;
/// The Amazon SES API v2 arms: the six resources of that control plane an
/// `AWS::SES::ConfigurationSetEventDestination`, `AWS::SES::ContactList`,
/// `AWS::SES::DedicatedIpPool`, `AWS::SES::MultiRegionEndpoint`, `AWS::SES::Tenant` and
/// `AWS::SES::VdmAttributes` declare. Visible to the rest of this service's state because
/// this family's own resource-type names and the properties three of those types take their
/// NAME from live beside those arms, and the registry of recognised types, the naming rules
/// and the pre-deployment property validation key their entries by them.
pub(in crate::state) mod ses_v2_resources;
/// The Amazon IVS REAL-TIME arms: the five `AWS::IVS::*` resources of the real-time (stages)
/// control plane. Visible to the rest of this service's state because this family's own
/// resource-type names and the identity of the service they call live beside those arms.
pub(in crate::state) mod ivs_realtime;
/// The Amazon IVS LOW-LATENCY arms: the five `AWS::IVS::*` resources of the low-latency
/// streaming control plane, which shares its `IVS` namespace with the real-time one. Visible to
/// the rest of this service's state because this family's own resource-type names live beside
/// those arms.
pub(in crate::state) mod ivs_resources;
/// The Amazon IVS CHAT arms: the two `AWS::IVSChat::*` resources of that control plane.
/// Visible to the rest of this service's state because this family's own resource-type names
/// and the identity of the service they call live beside those arms.
pub(in crate::state) mod ivschat_resources;
/// The AWS Elemental MediaPackage v2 arms: the five `AWS::MediaPackageV2::*` resources of
/// that live-video control plane. Visible to the rest of this service's state because this
/// family's own resource-type names, the properties that address one of its resources and the
/// identity of the service they call live beside those arms.
pub(in crate::state) mod mediapackagev2_resources;
/// The AWS X-Ray GROUP arms, beside the sampling-rule arms of the same service in
/// [`platform_services`]: a group's identity is an ARN X-Ray draws per group, so its create,
/// delete and read are their own concern.
mod xray_groups;
/// The AWS X-Ray RESOURCE POLICY arms, beside the group and sampling-rule arms of the same
/// service: a policy is addressed by its NAME alone and is stored by a put rather than a
/// create, so its write, delete and read are their own concern. Visible to the rest of this
/// service's state because the type's own name and the properties it publishes live there,
/// beside the arms that provision it.
pub(in crate::state) mod xray_resource_policies;
/// The AWS WAF LOGGING CONFIGURATION arm, beside the four WAFv2 entity types and the web ACL
/// association of the same service
/// ([`application_services::wafv2_resources`]): a configuration is no entity of AWS WAF's own
/// but the record that puts a web ACL's traffic into the destinations it names, stored by a
/// put rather than a create, so its write, delete and read are their own concern. Visible to
/// the rest of this service's state because the type's own name, the properties it publishes
/// and the property its identity is live there, beside the arms that provision it.
pub(in crate::state) mod wafv2_logging;
/// The Amazon CloudWatch Synthetics arms: the canary an `AWS::Synthetics::Canary` declares and
/// the group an `AWS::Synthetics::Group` declares, each created in that service so a client's
/// own `GetCanary`, `GetGroup` and `ListGroups` resolve the identities the stack publishes.
/// Visible to the rest of this service's state because both types' own NAMES live there,
/// beside the arms that provision them, and the catalogue of declarable types and the naming
/// rules key their entries for them by those names.
pub(in crate::state) mod synthetics_resources;
use synthetics_resources::*;
mod route53_policies;
/// Applying a CHANGED declaration to an Amazon Route 53 resource the stack already has — the
/// call each of its types takes a new setting through — and the tag reconciliation a hosted
/// zone and a health check share, beside the create, delete and read arms
/// [`platform_services`] holds for the same service.
mod route53_in_place;
/// The FLEET types a stack launches instances with — the Amazon EC2 launch template and the
/// Auto Scaling group that launches from one: visible to the rest of this service's state
/// because the INSTANCES a group holds are read there too, where the signals a resource's
/// `CreationPolicy` waits for are accounted for
/// ([`super::provisioning::instance_signals`]).
pub(super) mod compute_fleet;
/// The scaling policies a stack attaches to an Auto Scaling group of [`compute_fleet`]'s.
pub(in crate::state) mod auto_scaling_policies;
/// The three other types a stack declares ON such a group — the lifecycle hook, the scheduled
/// action and the warm pool. Visible to the rest of this service's state because those types'
/// own NAMES live here, beside the arms that provision them.
pub(in crate::state) mod auto_scaling_group_children;
mod network_and_delivery;
/// The AWS Certificate Manager arms that act on a resource the stack ALREADY has — the call a
/// changed declaration of one of its three types reaches ACM through, and the calls the tag
/// set such a resource is to end up carrying is reconciled with — together with the whole
/// lifecycle of the ACME EXTERNAL ACCOUNT BINDING type. Visible to the rest of this service's
/// state because that type's own NAME and its create-only properties live there, beside the
/// arms that provision it.
pub(in crate::state) mod acm_resources;
use acm_resources::*;
/// Applying a CHANGED declaration to an Amazon EC2 resource that already exists: the calls
/// each of that service's types takes a new property value through, and the tag reconciliation
/// every one of them shares. Visible to the rest of this service's state because the EC2 types
/// whose arms live beside the deployment algorithm reach the same calls
/// ([`super::provisioning::ec2_vpc_network`], [`super::provisioning::ec2_instance`]).
pub(in crate::state) mod ec2_in_place;
/// Applying a CHANGED `AWS::EKS::Cluster` declaration to the cluster a stack already has:
/// the calls that type's updatable properties take a new value through, and the tag
/// reconciliation its `Tags` property is applied by — the in-place half of the cluster's own
/// arms in [`network_and_delivery`]. Visible to the rest of this service's state because the
/// CREATE-ONLY half of that split lives here beside it
/// ([`super::template::replacement_properties`] reads it).
pub(in crate::state) mod eks_cluster_in_place;
/// The Amazon EKS arms of the two types a stack declares ON a cluster — the add-on and the
/// managed node group — beside the cluster's own arms in [`network_and_delivery`]: each is a
/// child resource addressed by the cluster that holds it and its own name, which is a
/// concern of its own.
mod eks_cluster_workloads;
/// The Amazon EKS arm of the OIDC identity provider a stack associates WITH a cluster,
/// beside the cluster's own arms in [`network_and_delivery`]: the configuration is addressed
/// by the cluster it is on and the `{type, name}` pair that identifies it, through actions
/// of its own rather than a path, which is a concern of its own. Visible to the rest of this
/// service's state because the type's own NAME lives here, beside the arm that provisions
/// it.
pub(in crate::state) mod eks_identity_provider_config;
/// The Amazon EKS arms of the two types a stack declares on a cluster beside its add-ons and
/// node groups: the managed CAPABILITY whose software that service runs for the cluster, and
/// the successor CERTIFICATE AUTHORITY a stack appends to it. Visible to the rest of this
/// service's state because both types' own names and create-only properties live here, beside
/// the arms that provision them ([`super::template::replacement_properties`] reads which of
/// them are create-only).
pub(in crate::state) mod eks_capabilities;
/// The Amazon S3 Tables arms: the table bucket a stack creates in that service, which is
/// keyed by its own ARN rather than by a name, the namespace it holds and the TABLE inside
/// that namespace. Visible to the rest of this service's state because the table type's own
/// property names live here, beside the arms that carry each of them to that service
/// ([`super::template::replacement_properties`] reads which of them are create-only).
pub(in crate::state) mod s3_table_buckets;
mod ssm_associations;
/// The two readings every per-type arm here needs about one declaration and the answer the
/// owning service gave it — the request a declaration describes, and the identifier that
/// service minted — which the AWS Systems Manager arms below share.
mod declared_requests;
use declared_requests::*;
/// The AWS Systems Manager MAINTENANCE WINDOW arms: visible to the rest of this service's
/// state because all three types' own NAMES live here, beside the arms that provision them.
pub(in crate::state) mod ssm_maintenance_windows;
/// The AWS Systems Manager OpsCenter arm: the OpsItem an `AWS::SSM::OpsItem` declares. Visible
/// to the rest of this service's state for the same reason — the type's own NAME lives here.
pub(in crate::state) mod ssm_ops_items;
/// The AWS Systems Manager TAG PLANE: the one reconciliation every type whose tags that
/// service holds shares, since all three of its tagging calls address a resource by the same
/// `(ResourceType, ResourceId)` pair.
mod ssm_tag_plane;
/// The AWS Systems Manager RESOURCE POLICY arm, beside the type's own name and the attributes
/// it publishes, which the return-value catalogue keys its entry for the type by.
pub(in crate::state) mod ssm_resource_policies;
/// The AWS Systems Manager SERVICE SETTING arms, beside the type's own name and the property
/// its identity is read from, which the naming rules key their entry for the type by.
pub(in crate::state) mod ssm_service_settings;
/// The Amazon Application Recovery Controller ZONAL SHIFT arms, beside both types' own names,
/// the property one of them is identified by and the attributes the other publishes — which
/// the registry of recognised types, the return-value catalogue and the naming rules each key
/// their entries by.
pub(in crate::state) mod arc_zonal_shift;
/// The Amazon Application Recovery Controller REGION SWITCH arm: the plan an
/// `AWS::ARCRegionSwitch::Plan` declares, beside the type's own name, the attributes it
/// publishes and its create-only properties — which the registry of recognised types, the
/// return-value catalogue, the primary-identifier reading and the replacement rules each key
/// their entries by.
pub(in crate::state) mod arc_region_switch_plans;
/// The AWS CodeConnections arms: the connection an `AWS::CodeConnections::Connection` declares
/// and the host an `AWS::CodeConnections::Host` declares, beside the two type names, the
/// attributes each publishes and their create-only properties — which the registry of
/// recognised types, the return-value catalogue, the primary-identifier reading and the
/// replacement rules each key their entries by.
pub(in crate::state) mod codeconnections_resources;
/// The arm of the EARLIER endpoint of that same API: the connection an
/// `AWS::CodeStarConnections::Connection` declares, beside the type's own name — which the
/// registry of recognised types, the return-value catalogue, the primary-identifier reading and
/// the replacement rules each key their entries by.
pub(in crate::state) mod codestarconnections_resources;
/// The AWS Auto Scaling SCALING PLAN arm: the plan an `AWS::AutoScalingPlans::ScalingPlan`
/// declares, beside the type's own name and the attributes it publishes — which the registry of
/// recognised types, the return-value catalogue and the primary-identifier reading each key
/// their entries by.
pub(in crate::state) mod autoscaling_plans;
/// The AWS Systems Manager DOCUMENT arms: visible to the rest of this service's state because
/// the type's own NAME lives here, beside the arms that provision it.
pub(in crate::state) mod ssm_documents;
/// The six Amazon Cognito user-pool types a template declares ON a pool that exists — the
/// pool's log delivery configuration, the threat-protection and hosted-UI configurations of one
/// of its app clients, the membership of one of its users in one of its groups, and the
/// managed-login branding style and terms documents of an app client. Visible to the rest of
/// this service's state because each type's own NAME, the parts of its primary identifier and
/// the attributes it publishes live here, beside the arms that provision it — which the
/// registry of recognised types, the return-value catalogue and the replacement rules each key
/// their entries by.
pub(in crate::state) mod cognito_user_pool_bindings;
mod resource_groups;
/// The Amazon CloudWatch Application Insights arm: the application an
/// `AWS::ApplicationInsights::Application` declares, created in the service that owns it so a
/// client's own read of that service resolves the application the stack publishes.
mod application_insights;
/// The AWS Batch JOB DEFINITION arms, beside the compute environment, job queue and service
/// environment arms the same owning service has in [`network_and_delivery`]: a revision's
/// identity is the revision-qualified ARN that service allocates, which makes its create,
/// delete and read a concern of their own.
mod batch_job_definitions;
/// The AWS Batch SHARING-plane arms, beside the four type arms the same owning service has in
/// [`network_and_delivery`] and [`batch_job_definitions`]: the scheduling policy a job queue is
/// scheduled by and the quota share created ON a queue, each identified by the ARN that service
/// answered rather than by a name.
mod batch_share_policies;
/// The AWS Batch CONSUMABLE RESOURCE arms, beside the other arms the same owning service has
/// in [`network_and_delivery`], [`batch_job_definitions`] and [`batch_share_policies`]: the
/// resource a job's `consumableResourceProperties` claims quantity of, identified by the ARN
/// AWS Batch holds it under rather than by a name.
mod batch_consumable_resources;
pub(super) mod elasticache_caches;
/// The Amazon ElastiCache SERVERLESS cache arm: the cache an
/// `AWS::ElastiCache::ServerlessCache` declares, created in the service that owns it so every
/// rule `CreateServerlessCache` applies to the declared properties decides the resource's
/// fate and a client's own read of that service resolves the cache the stack publishes.
pub(super) mod elasticache_serverless_caches;
/// The Amazon ElastiCache REPLICATION GROUP arm: the group an
/// `AWS::ElastiCache::ReplicationGroup` declares, created in the service that owns it so every
/// rule `CreateReplicationGroup` applies to the declared properties decides the resource's
/// fate and a client's own read of that service resolves the group the stack publishes.
/// Visible to the rest of this service's state because the type's own NAME lives here, beside
/// the arms that provision it, and the naming rules key their entries for it by that name.
pub(in crate::state) mod elasticache_replication_groups;
/// The Amazon ElastiCache CACHE SUBNET GROUP arm: the group an `AWS::ElastiCache::SubnetGroup`
/// declares, created in the service that owns it so a cache's `CacheSubnetGroupName` and a
/// client's own read of that service resolve the name the stack publishes. Visible for the
/// reason the replication group's module is.
pub(in crate::state) mod elasticache_subnet_groups;
/// The Amazon RDS DB CLUSTER arm: the cluster an `AWS::RDS::DBCluster` declares, created in
/// the service that owns it so a member DB instance of that cluster resolves it.
pub(super) mod rds_db_clusters;
/// The IAM role associations an `AWS::RDS::DBInstance` or an `AWS::RDS::DBCluster` declares,
/// which are calls of their own on the resource the type's own arms create.
mod rds_role_associations;
/// `AWS::RDS::DBInstance`'s half of the role-association record, beside the walk that takes
/// it: the DB instance is the type whose create and modify carry no `AssociatedRoles` member
/// at all.
mod rds_db_instance_roles;
/// The DB parameter group an `AWS::RDS::DBInstance` declaration puts the instance on, applied
/// so the engine really runs under it before the stack reports the resource deployed — which
/// Amazon RDS does not do on its own for an association.
mod rds_parameter_group_application;
/// The endpoints an `AWS::RDS::DBCluster` and an `AWS::RDS::DBInstance` publish, read off
/// Amazon RDS once it reports the resource serving so a stack output carries the address a
/// client really connects to.
mod rds_published_endpoints;
/// The TAGS Amazon RDS holds on a resource a stack already created, reconciled through that
/// service's own tagging calls — the one arm every Amazon RDS type whose tags it holds
/// shares, because no call that changes such a resource carries a tag.
mod rds_tags;
/// The Amazon RDS OPTION GROUP arm: the group an `AWS::RDS::OptionGroup` declares, created in
/// the service that owns it so a DB instance's `OptionGroupName` and a client's own read of
/// that service resolve the name the stack publishes.
pub(super) mod rds_option_groups;
/// The Amazon RDS SNAPSHOT arms: the snapshot an `AWS::RDS::DBSnapshot` takes of a DB instance
/// and the one an `AWS::RDS::ClusterSnapshot` takes of a DB cluster, taken in the service that
/// owns them so a client's own read of that service reports the snapshot the stack declared.
/// Visible to the rest of this service's state because the two types' own NAMES live here,
/// beside the arms that provision them.
pub(in crate::state) mod rds_snapshots;
/// The Amazon RDS CUSTOM CLUSTER ENDPOINT arm: the endpoint an `AWS::RDS::DBClusterEndpoint`
/// declares on a DB cluster, created in the service that owns it so the address the stack
/// publishes is the one that service assigned. Visible to the rest of this service's state for
/// the reason the snapshots' module is.
pub(in crate::state) mod rds_cluster_endpoints;
/// The Amazon RDS GLOBAL DATABASE arm: the global cluster an `AWS::RDS::GlobalCluster`
/// declares, created in the service that owns it so a DB cluster that joins it and a client's
/// own read of that service resolve the one the stack publishes.
pub(in crate::state) mod rds_global_clusters;
/// The Amazon RDS EVENT SUBSCRIPTION arm: the subscription an `AWS::RDS::EventSubscription`
/// declares, created in the service that owns it so a client's own `DescribeEventSubscriptions`
/// resolves the name the stack publishes. Visible to the rest of this service's state because
/// the type's own NAME lives here, beside the arms that provision it, and the catalogue of
/// declarable types and the naming rules key their entries for it by that name.
pub(in crate::state) mod rds_event_subscriptions;
/// The Amazon Neptune RELATIONAL arms: the two parameter-group levels, the subnet group, the
/// event notification subscription and
/// the global database an `AWS::Neptune::*` type declares, each registered against the arm the
/// Amazon RDS type of the same document has — one front door serves both control planes.
/// Visible to the rest of this service's state because the types' own NAMES live here, beside
/// the registrations, and the naming rules and the type catalogue key their entries by them.
pub(in crate::state) mod neptune_relational;
/// The Amazon DocumentDB arms: the cluster, the member instance, the subnet group and the
/// cluster parameter group an `AWS::DocDB::*` type declares, each created through the
/// relational front door that serves that control plane. Visible to the rest of this
/// service's state because the types' own NAMES and the attributes they publish live here,
/// beside the arms, and the naming rules and the return-value catalogue key their entries by
/// them.
pub(in crate::state) mod docdb_resources;
pub(super) mod redshift_parameter_groups;
/// The Amazon Redshift SNAPSHOT COPY GRANT arm: the grant an
/// `AWS::Redshift::SnapshotCopyGrant` declares, created in the service that owns it so a
/// client's own read of that service resolves the name the stack publishes.
pub(super) mod redshift_snapshot_copy_grants;
/// The Amazon Redshift EVENT SUBSCRIPTION arm: the subscription an
/// `AWS::Redshift::EventSubscription` declares, created in the service that owns it so a
/// client's own `DescribeEventSubscriptions` resolves the name the stack publishes. Visible to
/// the rest of this service's state because the type's own NAME lives here, beside the arms
/// that provision it, and the catalogue of declarable types and the naming rules key their
/// entries for it by that name.
pub(in crate::state) mod redshift_event_subscriptions;
/// The Amazon Redshift SNAPSHOT SCHEDULE arm: the schedule an
/// `AWS::Redshift::SnapshotSchedule` declares, created in the service that owns it so a
/// client's own `DescribeSnapshotSchedules` resolves the identifier the stack publishes.
/// Visible to the rest of this service's state because the type's own NAME lives here, beside
/// the arms that provision it, and the catalogue of declarable types and the naming rules key
/// their entries for it by that name.
pub(in crate::state) mod redshift_snapshot_schedules;
/// The Amazon Redshift USAGE LIMIT arm: the limit an `AWS::Redshift::UsageLimit` declares on
/// one feature of one cluster, created in the service that owns it so a client's own
/// `DescribeUsageLimits` resolves the identifier the stack publishes. Visible for the reason
/// the schedule's module is.
pub(in crate::state) mod redshift_usage_limits;
/// The Amazon Redshift SCHEDULED ACTION arm: the action an `AWS::Redshift::ScheduledAction`
/// declares, created in the service that owns it so a client's own `DescribeScheduledActions`
/// resolves the name the stack publishes. Visible for the reason the schedule's module is.
pub(in crate::state) mod redshift_scheduled_actions;
/// The Amazon Redshift manual CLUSTER SNAPSHOT arm: the snapshot an `AWS::Redshift::Snapshot`
/// declares of a cluster, taken in the service that owns it so a client's own
/// `DescribeClusterSnapshots` resolves the identifier the stack publishes. Visible for the
/// reason the schedule's module is.
pub(in crate::state) mod redshift_cluster_snapshots;
/// The Amazon MemoryDB group arms: the parameter group and the subnet group a cluster's
/// configuration is declared with, created in the service that owns them so a client's own
/// read of that service resolves the names and ARNs the stack publishes.
pub(super) mod memorydb_groups;
/// The Amazon MemoryDB ACCESS CONTROL arms: the user an `AWS::MemoryDB::User` declares and
/// the ACL an `AWS::MemoryDB::ACL` declares, created in the service that owns them so a
/// client's own `DescribeUsers`/`DescribeACLs` resolves the names and ARNs the stack
/// publishes. Visible to the rest of this service's state because the two types' own NAMES
/// live here, beside the arms that provision them, and the naming rules key their entries for
/// them by those names.
pub(in crate::state) mod memorydb_access;
/// The AWS CodePipeline WEBHOOK arms, beside the pipeline and custom-action-type arms the
/// same owning service has in [`application_services`]: a webhook is a resource of its own in
/// that API, created by `PutWebhook` and reported by `ListWebhooks`, so its create, delete
/// and read are their own concern.
mod codepipeline_webhooks;
/// The AWS CodeBuild COMPUTE FLEET arms: the fleet an `AWS::CodeBuild::Fleet` declares,
/// created in CodeBuild itself so the ARN the stack publishes is one `ListFleets` reports.
/// Visible to the rest of this service's state because the type's own NAME lives here, beside
/// the arms that provision it, and the naming rules and the identity catalogue key their
/// entries for it by that name.
pub(in crate::state) mod codebuild_fleets;
/// The AWS CodeArtifact PACKAGE GROUP arms, beside the domain and repository arms the same
/// owning service has in [`network_and_delivery`]: a package group is addressed by the PATTERN
/// that identifies it rather than by a name, and its ARN is the one CodeArtifact minted, so its
/// create, update, delete and read are their own concern. Visible to the rest of this service's
/// state because the type's own NAME lives here, beside the arms that provision it, and the
/// identity and replacement catalogues key their entries for it by that name.
pub(in crate::state) mod codeartifact_package_groups;
/// The per-type READ arm of every type here — what the owning service reports a
/// provisioned resource's configuration to be now, which is what drift detection compares
/// a stack's expected configuration against. One `impl Provisioner` of its own, so this
/// file holds the dispatch enum and the write arms.
mod reported_configuration;
/// The Amazon EMR arms of the types a stack declares BESIDE a cluster — the security
/// configuration, the Studio and a Studio's session mapping — whose own arms are
/// [`data_and_storage`]'s. Visible to the rest of this service's state because those three
/// types' own NAMES live here, beside the arms that provision them, and the naming rules and
/// the return-value catalogue key their entries for them by those names.
pub(in crate::state) mod emr_resources;
/// The Amazon EMR Serverless arms: the application an `AWS::EMRServerless::Application`
/// declares, created through that service's own `CreateApplication` so the id the stack
/// publishes is the one EMR Serverless minted. Visible to the rest of this service's state
/// because the type's own NAME, the attributes it publishes and the form of the identifier that
/// service mints live here, beside the arms that provision it.
pub(in crate::state) mod emr_serverless_applications;
use emr_serverless_applications::*;
/// The Amazon EMR on EKS arm: the virtual cluster an `AWS::EMRContainers::VirtualCluster`
/// declares, created through that service's own `CreateVirtualCluster` so the id the stack
/// publishes is the one EMR on EKS minted. Visible to the rest of this service's state because
/// the type's own NAME, the attributes it publishes and the form of the identifier that service
/// mints live here, beside the arms that provision it.
pub(in crate::state) mod emr_containers_virtual_clusters;
use emr_containers_virtual_clusters::*;
/// The other two Amazon EMR on EKS arms: the job template an `AWS::EMRContainers::JobTemplate`
/// declares and the security configuration an `AWS::EMRContainers::SecurityConfiguration`
/// declares, each created through that service's own create so the ARN the stack publishes is the
/// one EMR on EKS built. Visible to the rest of this service's state for the reason the virtual
/// cluster's arm is: each type's own NAME, the attributes it publishes and the form of the
/// identifier that service mints live here.
pub(in crate::state) mod emr_containers_estate;
use emr_containers_estate::*;
use codebuild_fleets::*;
use codeartifact_package_groups::*;
/// The catalogue entries of the Amazon Bedrock AgentCore family, beside that family's own
/// resource-type NAMES. Visible to the rest of this service's state for the reason
/// [`emr_resources`]' are: the registry of recognised types, the return-value catalogue and
/// the primary-identifier table each key an entry by one of those names.
pub(in crate::state) mod type_registry;
pub(in crate::state) use type_registry::*;
/// The Amazon Bedrock AgentCore arms: the agent runtime's and the memory's, plus the readers
/// every arm of that family shares. Visible to the rest of this service's state because this
/// family's own resource-type names live beside those arms.
pub(in crate::state) mod bedrock_agentcore;
/// The same family's gateway, gateway-target and sandbox arms.
pub(in crate::state) mod bedrock_agentcore_gateways;
/// The rest of that family's estate: the arms of the thirteen types the two files above do
/// not carry. Visible to the rest of this service's state because the return-value
/// catalogue, the primary-identifier table and the naming rules each key an entry by one of
/// those types' own properties and attributes, which live beside these arms.
pub(in crate::state) mod bedrock_agentcore_estate;
use bedrock_agentcore::*;
use bedrock_agentcore_estate::*;
use bedrock_agentcore_gateways::*;
use codepipeline_webhooks::*;
use memorydb_groups::*;
use memorydb_access::*;
use elasticache_caches::*;
use elasticache_serverless_caches::*;
use elasticache_replication_groups::*;
use elasticache_subnet_groups::*;
use rds_db_clusters::*;
use rds_tags::*;
use redshift_parameter_groups::*;
use redshift_snapshot_copy_grants::*;
use redshift_event_subscriptions::*;
use redshift_snapshot_schedules::*;
use redshift_usage_limits::*;
use redshift_scheduled_actions::*;
use redshift_cluster_snapshots::*;
use ssm_associations::*;
use ssm_maintenance_windows::*;
use ssm_documents::*;
use resource_groups::*;
use application_insights::*;
use auto_scaling_policies::*;
use auto_scaling_group_children::*;
use batch_job_definitions::*;
/// The AWS Batch IN-PLACE arms: applying a changed declaration to the job queue, service
/// environment or scheduling policy a stack already created, through the one call AWS Batch
/// publishes for reconfiguring each where it stands — beside the creates, deletes and reads
/// of those types ([`network_and_delivery`], [`batch_share_policies`]).
mod batch_in_place;
use batch_in_place::*;
/// Applying a CHANGED `AWS::Kinesis::Stream` declaration to the data stream a stack already
/// has: the Amazon Kinesis Data Streams call each of that type's updatable properties takes a
/// new value through — the in-place half of the stream's own arms in [`data_and_storage`].
mod kinesis_stream_in_place;
use kinesis_stream_in_place::*;
pub(crate) use batch_consumable_resources::*;
pub(crate) use batch_share_policies::*;
use compute_fleet::*;
pub(crate) use network_and_delivery::*;
use ec2_in_place::{
    applied_in_place, retag_ec2_resource, update_ec2_security_group, update_ec2_subnet,
    update_ec2_vpc,
};
use eks_cluster_in_place::*;
use eks_capabilities::*;
use eks_cluster_workloads::*;
use eks_identity_provider_config::*;
use s3_table_buckets::*;
use platform_services::*;
use ses_email_identities::*;
use ses_mail_manager::*;
use ses_v2_resources::*;
use ivs_realtime::*;
use ivs_resources::*;
use ivschat_resources::*;
use mediapackagev2_resources::*;
use xray_groups::*;
use xray_resource_policies::*;
use route53_policies::*;
pub(crate) use application_services::*;
use cloudwatch_alarms::*;
use cloudwatch_composite_alarms::*;
use ecs_services::*;
use ecs_capacity_providers::*;
use ecs_cluster_capacity_providers::*;
use ecs_task_sets::*;
use config_recording::*;
use bedrock_guardrails::*;
use bedrock_control_plane::*;
use bedrock_knowledge_bases::*;
use bedrock_data_sources::*;
use bedrock_flows::*;
use bedrock_prompts::*;
use bedrock_retrieval_instructions::*;
use bedrock_flow_versions::*;
use bedrock_sessions::*;
use bedrock_inference_profiles::*;
use sagemaker_resources::*;
/// The AWS Direct Connect arms: the gateway an `AWS::DirectConnect::DirectConnectGateway`
/// declares and the group an `AWS::DirectConnect::ResiliencyGroup` declares, created in the
/// service that owns them so a client's own `DescribeDirectConnectGateways`,
/// `GetResiliencyGroup` and `ListResiliencyGroups` resolve the identities the stack publishes.
mod directconnect_resources;
use directconnect_resources::*;
use braket_spending_limits::*;
/// The AWS Serverless Application Repository arm: the application an
/// `AWS::ServerlessRepo::Application` declares, published in the service that owns it so a
/// client's own `GetApplication` and `ListApplications` resolve the identity the stack
/// publishes. Visible to the rest of this service's state because the catalogue of declarable
/// types, the return-value table and the replacement catalogue each key an entry for this type.
pub(in crate::state) mod serverlessrepo_applications;
use serverlessrepo_applications::*;
use aps_resources::*;
use polly_lexicons::*;
use aiops_investigation_groups::*;
/// The AWS HealthLake arms: the FHIR data store an `AWS::HealthLake::FHIRDatastore` declares
/// and the data transformation profile an `AWS::HealthLake::DataTransformationProfile`
/// declares, each created in the service that owns it so a client's own
/// `DescribeFHIRDatastore`, `ListFHIRDatastores`, `GetDataTransformationProfile` and
/// `ListDataTransformationProfiles` resolve the identities the stack publishes.
mod healthlake_resources;
use healthlake_resources::*;
/// The AWS HealthImaging arm: the data store an `AWS::HealthImaging::Datastore` declares,
/// created in the service that owns it so a client's own `GetDatastore`, `ListDatastores` and
/// `ListTagsForResource` resolve the identity the stack publishes. Visible to the rest of this
/// service's state because the catalogue of declarable types, the return-value catalogue, the
/// naming rules, the primary-identifier table and the replacement catalogue each key an entry
/// for the type this arm provisions.
pub(in crate::state) mod health_imaging_datastores;
use health_imaging_datastores::*;
use ssm_quicksetup_configuration_managers::*;
use iot_core_device_advisor_suite_definitions::*;
use iotsitewise_asset_models::*;
use bcm_dashboards::*;
use application_signals::*;
use cleanrooms_ml_training_datasets::*;
use detective_graphs::*;
/// The AWS DEADLINE CLOUD LICENSING arms: the licence endpoint an
/// `AWS::Deadline::LicenseEndpoint` declares and the metered product an
/// `AWS::Deadline::MeteredProduct` declares, each created in the service that owns it so a
/// client's own `GetLicenseEndpoint`, `ListLicenseEndpoints` and `ListMeteredProducts` resolve
/// what the stack publishes. Visible to the rest of this service's state because the catalogue
/// of declarable types, the return-value catalogue, the naming rules and the primary-identifier
/// table each key an entry for the types these arms provision.
pub(in crate::state) mod deadline_resources;
use deadline_resources::{
    create_deadline_resource, delete_deadline_resource, describe_deadline_resource,
    license_endpoint_readiness, license_endpoint_ready_attributes, license_endpoint_removal,
};
use global_accelerator::{
    create_global_accelerator_resource, delete_global_accelerator_resource,
    describe_global_accelerator_resource,
};
use codeguruprofiler_profiling_groups::*;
use internetmonitor_monitors::{
    create_internetmonitor_monitor, delete_internetmonitor_monitor,
    describe_internetmonitor_monitor, internetmonitor_monitor_readiness,
    internetmonitor_monitor_ready_attributes, retag_internetmonitor_monitor,
    update_internetmonitor_monitor,
};
use securityhub_v2::{
    create_securityhub_v2_resource, delete_securityhub_v2_resource,
    describe_securityhub_v2_resource,
};
/// The AWS TRANSFER FAMILY arms beside the server's: the imported certificate, the AS2
/// profile, the workflow and the connector an `AWS::Transfer::{Certificate,Profile,Workflow,\
/// Connector}` declares, each created in the service that owns it so a client's own
/// `ListCertificates`, `ListProfiles`, `ListWorkflows`, `ListConnectors` and every describe
/// resolve the identifiers the stack publishes. Visible to the rest of this service's state
/// because the return-value catalogue, the naming rules and the primary-identifier table each
/// key an entry for the four types these arms provision.
pub(in crate::state) mod transfer_resources;
use inspectorv2_resources::*;
use chatbot_custom_actions::*;
use supportauthz_support_permits::*;
/// The CloudHSM cluster arms. Visible to the rest of this service's state because the
/// catalogue of declarable types, the naming rules and the return-value catalogue each key an
/// entry for the type these arms provision.
pub(in crate::state) mod cloudhsm_clusters;
use cloudhsm_clusters::*;
/// The Clean Rooms and Clean Rooms ML ESTATE arms: the collaboration, the membership, the
/// configured model algorithm and its association a template declares, each created in the
/// service that owns it so a client's own read resolves the identity the stack published.
/// Visible to the rest of this service's state because the catalogue of declarable types, the
/// naming rules and the return-value catalogue each key an entry for the types these arms
/// provision.
pub(in crate::state) mod cleanrooms_estate;
use cleanrooms_estate::{
    create_association, create_collaboration, create_configured_model_algorithm,
    create_membership, delete_association, delete_collaboration,
    delete_configured_model_algorithm, delete_membership, describe_association,
    describe_collaboration, describe_configured_model_algorithm, describe_membership,
};
/// The Clean Rooms COLLABORATION-CONTENT arms: the configured table, its association inside a
/// membership, the analysis template and the privacy budget template a template declares, each
/// created in Clean Rooms so a client's own read resolves the identity the stack published.
/// Visible to the rest of this service's state for the same reason the estate's arms are: the
/// catalogue of declarable types, the naming rules and the return-value catalogue each key an
/// entry for the types these arms provision.
///
/// Reached by PATH rather than by imported names: four of its arms carry the same names as the
/// estate's own ([`cleanrooms_estate::create_association`] and its siblings), the two families
/// each having a resource called an association.
pub(in crate::state) mod cleanrooms_tables;
/// The Amazon GameLift Servers arms: the custom game build an `AWS::GameLift::Build` declares
/// and the Realtime script an `AWS::GameLift::Script` declares, each created in the service
/// that owns it so a client's own `DescribeBuild` and `DescribeScript` resolve the identities
/// the stack publishes.
mod gamelift_resources;
use gamelift_resources::*;
/// The Amazon GameLift Servers game-hosting ESTATE arms: the routing alias, the custom
/// location, the hosting fleet, the game session queue, the matchmaking rule set and the
/// matchmaking configuration a template declares, each created in the service that owns it so
/// a client's own read resolves the identity the stack published. Visible to the rest of this
/// service's state because the catalogue of declarable types and the return-value catalogue
/// each key an entry for the types these arms provision, and because the `Resource` these arms
/// are reached through travels on the `Provisioner` variant the catalogue decides.
pub(in crate::state) mod gamelift_estate;
use gamelift_estate::*;
/// The Amazon AppStream 2.0 arms: the streaming fleet, the stack, the association between
/// them and the image builder a template declares, each created in the service that owns it so
/// a client's own `DescribeFleets`, `DescribeStacks`, `ListAssociatedFleets` and
/// `DescribeImageBuilders` resolve the names the stack published. Visible to the rest of this
/// service's state because the catalogue of declarable types and the naming rules each key an
/// entry for the types these arms provision, and because the `Resource` these arms are reached
/// through travels on the `Provisioner` variant the catalogue decides.
pub(in crate::state) mod appstream_resources;
use appstream_resources::{
    appstream_readiness, create_appstream_resource, delete_appstream_resource,
    describe_appstream_resource,
};
/// The further Amazon AppStream 2.0 arms: the app block, the application, the directory
/// config, the entitlement, the user and the two bindings a template declares, each created in
/// the service that owns it so a client's own `DescribeAppBlocks`, `DescribeApplications`,
/// `DescribeDirectoryConfigs`, `DescribeEntitlements`, `DescribeUsers`,
/// `ListEntitledApplications` and `DescribeUserStackAssociations` resolve the identities the
/// stack published. Visible to the rest of this service's state for the reason the family
/// above it is.
pub(in crate::state) mod appstream_estate;
use appstream_estate::{
    create_appstream_estate_resource, delete_appstream_estate_resource,
    describe_appstream_estate_resource, update_appstream_estate_resource,
};
/// The EC2 Image Builder arms: the component, the container recipe, the infrastructure
/// configuration, the distribution configuration and the image pipeline a template declares,
/// each created in the service that owns it so a client's own `GetComponent`,
/// `GetContainerRecipe`, `GetInfrastructureConfiguration`, `GetDistributionConfiguration` and
/// `GetImagePipeline` resolve the ARNs the stack published. Visible to the rest of this
/// service's state because the catalogue of declarable types, the naming rules and the
/// service-assigned identities each key an entry for the types these arms provision, and
/// because the `Resource` these arms are reached through travels on the `Provisioner` variant
/// the catalogue decides.
pub(in crate::state) mod imagebuilder_resources;
use imagebuilder_resources::{
    create_imagebuilder_resource, delete_imagebuilder_resource, describe_imagebuilder_resource,
};
/// The Amazon EC2 INSTANCE CONNECT ENDPOINT arm: the endpoint a template declares, created in
/// the service that owns it so a client's own `DescribeInstanceConnectEndpoints` resolves the
/// id the stack published. Visible to the rest of this service's state because the catalogue of
/// declarable types and the service-assigned identities each key an entry for the type this arm
/// provisions.
pub(in crate::state) mod ec2_instance_connect_endpoints;
use ec2_instance_connect_endpoints::{
    create_instance_connect_endpoint, delete_instance_connect_endpoint,
    describe_instance_connect_endpoint, instance_connect_endpoint_readiness,
    instance_connect_endpoint_ready_attributes, instance_connect_endpoint_removal,
};
/// The Amazon EC2 PLACEMENT GROUP arm: the group a template declares, created in the service that
/// owns it so a client's own `DescribePlacementGroups` resolves the name the stack published and
/// every instance placed in it lands in a group that exists. Visible to the rest of this service's
/// state because the catalogue of declarable types keys an entry for the type this arm provisions.
pub(in crate::state) mod ec2_placement_groups;
use ec2_placement_groups::{
    create_ec2_placement_group, delete_ec2_placement_group, describe_ec2_placement_group,
};
/// The further AWS Service Catalog arms: the tag option, the binding of one to a resource and
/// the access a portfolio grants a principal, each applied in the service that owns it so a
/// client's own `DescribeTagOption`, `ListResourcesForTagOption` and
/// `ListPrincipalsForPortfolio` resolve what the stack recorded. Visible to the rest of this
/// service's state because the catalogue of declarable types and the service-assigned
/// identities each key an entry for the types these arms provision, and because the `Resource`
/// these arms are reached through travels on the `Provisioner` variant the catalogue decides.
pub(in crate::state) mod service_catalog_tag_options;
use service_catalog_tag_options::{
    associate_service_catalog_principal, associate_service_catalog_tag_option,
    create_service_catalog_tag_option, delete_service_catalog_tag_option,
    describe_service_catalog_principal_association, describe_service_catalog_tag_option,
    describe_service_catalog_tag_option_association, disassociate_service_catalog_principal,
    disassociate_service_catalog_tag_option,
};
use backup_gateway_hypervisors::*;
/// The other five AWS Backup arms: the logically air-gapped vault, the audit report plan, the
/// restore testing plan and one of its selections, and the tiering configuration a template
/// declares, each created in the service that owns it so a client's own `DescribeBackupVault`,
/// `DescribeReportPlan`, `GetRestoreTestingPlan`, `GetRestoreTestingSelection` and
/// `GetTieringConfiguration` resolve the handles the stack published. Visible to the rest of
/// this service's state because the catalogue of declarable types, the naming rules and the
/// return values each key an entry for the types these arms provision, and because the
/// `Resource` these arms are reached through travels on the `Provisioner` variant the catalogue
/// decides.
pub(in crate::state) mod backup_resources;
use backup_resources::{
    backup_resource_readiness, backup_resource_ready_attributes, create_backup_resource,
    delete_backup_resource, describe_backup_resource, retag_backup_resource,
    update_backup_resource,
};
/// The AWS Backup LEGAL HOLD arms: the hold a template declares, placed in the service that owns
/// it so a client's own `GetLegalHold` resolves the identity the stack published, and released
/// through that service's own `CancelLegalHold` when the stack is deleted. Visible to the rest of
/// this service's state because the catalogue of declarable types, the replacement rules and the
/// return values each key an entry for the type these arms provision.
pub(in crate::state) mod backup_legal_holds;
use backup_legal_holds::{
    backup_legal_hold_readiness, backup_legal_hold_ready_attributes, cancel_backup_legal_hold,
    create_backup_legal_hold, describe_backup_legal_hold, retag_backup_legal_hold,
    update_backup_legal_hold,
};
use amplify_ui_builder::*;
use amplify_apps::*;
use amplify_branches::*;
use mwaa_environments::*;
/// The two Directory Service directory arms, whose own `DirectoryKind` says which type an arm
/// is working on. Visible to the rest of this service's state because that kind travels on the
/// `Provisioner` variant the catalogue above decides.
pub(in crate::state) mod directory_service_directories;
use directory_service_directories::*;
use customer_profiles_domains::*;
use rbin_rules::*;
// Selectively, so the module's own `Resource` discriminant stays spelled
// `kinesis_video::Resource` at every use site rather than entering this namespace.
use kinesis_video::{
    create_kinesis_video_resource, delete_kinesis_video_resource, describe_kinesis_video_resource,
    kinesis_video_readiness, kinesis_video_removal, retag_kinesis_video_resource,
    update_kinesis_video_resource,
};
use kinesis_resources::*;
// Selectively, so the module's own `Resource` discriminant stays spelled
// `kinesisanalyticsv2_applications::Resource` at every use site rather than entering this
// namespace.
use kinesisanalyticsv2_applications::{
    create_kinesisanalyticsv2_application, create_kinesisanalyticsv2_snapshot,
    delete_kinesisanalyticsv2_application, delete_kinesisanalyticsv2_snapshot,
    describe_kinesisanalyticsv2_resource, kinesisanalyticsv2_removal,
    kinesisanalyticsv2_snapshot_readiness, retag_kinesisanalyticsv2_resource,
    update_kinesisanalyticsv2_application,
};
use dlm_lifecycle_policies::*;
use omics_run_groups::*;
// Selectively, so the module's own `Resource` discriminant stays spelled
// `omics_resources::Resource` at every use site rather than entering this namespace.
use omics_resources::{
    create_omics_resource, delete_omics_resource, describe_omics_resource,
    omics_ready_attributes, omics_resource_readiness, retag_omics_resource, update_omics_resource,
};
use network_security_manager::*;
// Selectively, so the module's own `Resource` discriminant stays spelled
// `network_manager::Resource` at every use site rather than entering this namespace.
use network_manager::{
    create_network_manager_resource, delete_network_manager_resource,
    describe_network_manager_resource, update_network_manager_resource,
};
use neptune_graphs::*;
use redshift_serverless::*;
use glue_table_optimizers::*;
use glue_triggers::*;
use glue_classifiers::*;
use glue_connections::*;
use glue_partitions::*;
use glue_schema_registry::*;
use glue_catalog_encryption::*;
use glue_user_defined_functions::*;
use glue_data_quality::*;
use glue_integration_properties::*;
use glue_workflows::*;
use mediaconvert_certificates::*;
use lake_formation_permissions::*;
use lake_formation_data_cells_filters::*;
use iam_identities::*;
use data_and_storage::*;
// The readings of an `AWS::S3::Bucket`'s sub-resource configurations, re-exported for the
// provider half that applies a CHANGED declaration to a bucket that already exists
// ([`crate::state::provisioning::s3_bucket`]): that module writes each changed property through
// the call Amazon S3 publishes for it, and it reads the property with the SAME reader the create
// installs it through — so one declaration cannot mean two things.
pub(in crate::state) use data_and_storage::{
    declared_analytics_configurations, declared_bucket_encryption,
    declared_intelligent_tiering_configurations, declared_inventory_configurations,
    declared_lifecycle_configuration, declared_metrics_configurations,
    declared_notification_configuration, declared_ownership_controls,
    declared_public_access_block, declared_replication_configuration, ANALYTICS_CONFIGURATIONS,
    BUCKET_ENCRYPTION, INTELLIGENT_TIERING_CONFIGURATIONS, INVENTORY_CONFIGURATIONS,
    LIFECYCLE_CONFIGURATION, METRICS_CONFIGURATIONS, NOTIFICATION_CONFIGURATION,
    OWNERSHIP_CONTROLS, PUBLIC_ACCESS_BLOCK_CONFIGURATION, REPLICATION_CONFIGURATION,
};
// ...and the SECURITY CONTROLS that same type declares, for the same half
// ([`data_and_storage::bucket_security_controls`] states what each of them is).
pub(in crate::state) use data_and_storage::{
    declared_abac_status, declared_canned_acl, declared_object_lock_configuration, put_bucket_abac,
    ABAC_STATUS, ACCESS_CONTROL, OBJECT_LOCK_CONFIGURATION,
};
// The bucket POLICY type and the property naming the bucket whose policy it is, re-exported for
// the catalogue of create-only properties ([`crate::state::template::replacement_properties`]):
// that catalogue says a policy cannot be moved to another bucket, and it names the property
// through the same constant this arm addresses the bucket by, so one declaration cannot mean two
// things.
pub(in crate::state) use data_and_storage::{S3_BUCKET_POLICY, S3_BUCKET_POLICY_BUCKET_PROPERTY};
// The `AWS::ECR::RepositoryCreationTemplate` type's own NAME and the property its prefix — its
// primary identifier, and so its physical id — is declared under, re-exported for the catalogue
// of declarable types and the naming rule that reads that property: the type's name lives beside
// the arms that provision it, and one declaration cannot mean two things.
pub(in crate::state) use data_and_storage::{
    ECR_REPOSITORY_CREATION_TEMPLATE, ECR_TEMPLATE_PREFIX_PROPERTY,
};
use firehose_delivery_streams::*;
use emr_resources::*;

/// The Amazon API Gateway v2 ROUTING RULE arms: the rule an `AWS::ApiGatewayV2::RoutingRule`
/// declares on a custom domain name of that control plane, created there so a client's own
/// `GetRoutingRule` and `ListRoutingRules` resolve the identity the stack publishes. Visible
/// to the rest of this service's state because the return-value catalogue reads the
/// declaration's domain-name ARN through the same reading these arms address the rule by.
pub(in crate::state) mod apigatewayv2_routing_rules;
pub(in crate::state) use apigatewayv2_routing_rules::*;

/// The Amazon API Gateway v2 VPC LINK arms: the link an `AWS::ApiGatewayV2::VpcLink` declares,
/// created in that service so a client's own `GetVpcLink` resolves the identity the stack
/// publishes and a private integration naming it really reaches the subnets behind it. Visible
/// to the rest of this service's state because the return-value catalogue names the one
/// attribute this type publishes through the same constant these arms answer it under.
pub(in crate::state) mod apigatewayv2_vpc_links;
pub(in crate::state) use apigatewayv2_vpc_links::*;

/// The Amazon API Gateway v2 PORTAL PRODUCT arms: the product an
/// `AWS::ApiGatewayV2::PortalProduct` declares, created in that service so a client's own
/// `GetPortalProduct` resolves the identity the stack publishes and the pages of a published
/// portal can be created under it. Visible to the rest of this service's state because the
/// type's own NAME lives there, beside the arms that provision it, and the catalogue of
/// declarable types, the naming rules and the return-value catalogue key their entries for it
/// by that name.
pub(in crate::state) mod apigatewayv2_portal_products;
pub(in crate::state) use apigatewayv2_portal_products::*;

/// The Amazon API Gateway v2 MANAGED-OVERRIDE arms: the overrides an
/// `AWS::ApiGatewayV2::ApiGatewayManagedOverrides` declares for the stage, route and
/// integration that service manages for an api, written there so the api really serves what
/// the template configured. Visible to the rest of this service's state for the reason the
/// portal product's are.
pub(in crate::state) mod apigatewayv2_managed_overrides;
pub(in crate::state) use apigatewayv2_managed_overrides::*;

/// The AWS Client VPN family of Amazon EC2 — the endpoint and the ingress authorization rule
/// of one — whose arms are [`client_vpn`]'s. Visible to the rest of this service's state
/// because both types' own NAMES live there, beside the arms that provision them, and the
/// catalogue of declarable types, the naming rules and the return-value catalogue key their
/// entries for them by those names.
pub(in crate::state) mod client_vpn;
use client_vpn::*;

/// The Amazon EC2 ENCLAVE CERTIFICATE IAM ROLE ASSOCIATION arm: the access an
/// `AWS::EC2::EnclaveCertificateIamRoleAssociation` declares between an AWS Certificate
/// Manager certificate and the IAM role an ACM for Nitro Enclaves application runs as, granted
/// in the service that owns it so that service's own report of the certificate's roles names
/// it. Visible to the rest of this service's state because the type's own NAME, the properties
/// its identity IS and the attributes it publishes live there, beside the arm that provisions
/// it.
pub(in crate::state) mod enclave_certificate_associations;
use enclave_certificate_associations::*;

/// The Amazon Rekognition family — a face collection, a Custom Labels project and a dataset of
/// one — whose arms are [`rekognition_resources`]'s. Visible to the rest of this service's
/// state because all three types' own NAMES live there, beside the arms that provision them,
/// and the catalogue of declarable types, the naming rules and the return-value catalogue key
/// their entries for them by those names.
pub(in crate::state) mod rekognition_resources;
use rekognition_resources::*;

/// The Amazon Transcribe CUSTOM-INPUT family — a custom vocabulary, a medical custom
/// vocabulary, a vocabulary filter and a Call Analytics category — whose arms are
/// [`transcribe_resources`]'s. Visible to the rest of this service's state because all four
/// types' own NAMES live there, beside the arms that provision them, and the catalogue of
/// declarable types, the naming rules and the return-value catalogue key their entries for
/// them by those names.
pub(in crate::state) mod transcribe_resources;
use transcribe_resources::{
    create_transcribe_resource, delete_transcribe_resource, describe_transcribe_resource,
    transcribe_ready_attributes, transcribe_resource_readiness, update_transcribe_resource,
};

/// The Amazon Comprehend custom DOCUMENT CLASSIFIER — the model an
/// `AWS::Comprehend::DocumentClassifier` declares — whose arms are
/// [`comprehend_document_classifier`]'s. Visible to the rest of this service's state because the
/// type's own NAME, the ARN form of a classifier and the attribute it publishes live there,
/// beside the arms that provision it, and the catalogue of declarable types, the return-value
/// catalogue, the identity catalogue and the replacement catalogue key their entries for it by
/// those names.
pub(in crate::state) mod comprehend_document_classifier;
use comprehend_document_classifier::{
    comprehend_document_classifier_readiness, comprehend_document_classifier_removal,
    create_comprehend_document_classifier, delete_comprehend_document_classifier,
    describe_comprehend_document_classifier,
};

/// The Amazon Translate family — the parallel data resource and the custom terminology a
/// template declares — whose arms are [`translate_resources`]'s. Visible to the rest of this
/// service's state because both types' own NAMES live there, beside the arms that provision
/// them, and the catalogue of declarable types, the return-value catalogue and the naming rules
/// key their entries for them by those names.
pub(in crate::state) mod translate_resources;
use translate_resources::{
    create_translate_resource, delete_translate_resource, describe_translate_resource,
    translate_ready_attributes, translate_resource_readiness,
};

/// The Amazon Web Services Resource Explorer family — the Region's index, a view of it and the
/// Region's default-view association a template declares — whose arms are
/// [`resource_explorer`]'s. Visible to the rest of this service's state because all three
/// types' own NAMES live there, beside the arms that provision them, and the catalogue of
/// declarable types, the return-value catalogue and the naming rules key their entries for them
/// by those names.
pub(in crate::state) mod resource_explorer;
use resource_explorer::{
    create_resource_explorer_resource, delete_resource_explorer_resource,
    describe_resource_explorer_resource, resource_explorer_readiness,
    resource_explorer_ready_attributes, retag_resource_explorer_resource,
    update_resource_explorer_resource,
};

/// The AWS License Manager family — the license configuration, the license and the grant a
/// template declares — whose arms are [`license_manager`]'s. Visible to the rest of this
/// service's state because all three types' own NAMES live there, beside the arms that
/// provision them, and the catalogue of declarable types, the return-value catalogue, the
/// naming rules and the replacement rules key their entries for them by those names.
pub(in crate::state) mod license_manager;
use license_manager::{
    create_license_manager_resource, delete_license_manager_resource,
    describe_license_manager_resource, retag_license_manager_resource,
    update_license_manager_resource,
};

/// The API Portal family — the product, one page of it, the portal that publishes it and the
/// sharing policy put on it — whose arms are [`apiportal_resources`]'s. Visible to the rest of
/// this service's state because that module names the four types it serves, the ARNs that
/// service builds for them and the attributes each publishes, which the catalogue of declarable
/// types, the naming rules, the return-value catalogue and the replacement rules each key an
/// entry by.
pub(in crate::state) mod apiportal_resources;
use apiportal_resources::{
    create_apiportal_resource, delete_apiportal_resource, describe_apiportal_resource,
    retag_apiportal_resource, update_apiportal_resource,
};

/// The AWS End User Messaging SMS and Voice family — the configuration set, the opt-out
/// list, the protect configuration, the resource policy, the RCS agent, the registration and
/// the registration attachment a template declares — whose arms are [`sms_voice`]'s. Visible
/// to the rest of this service's state because that module names the seven types it serves,
/// and the catalogue of declarable types, the naming rules and the return-value catalogue
/// key their entries for them by those names.
pub(in crate::state) mod sms_voice;
use sms_voice::{
    create_sms_voice_resource, delete_sms_voice_resource, describe_sms_voice_resource,
    sms_voice_provisioner_for, update_sms_voice_resource_policy,
};

/// The AWS Resilience Hub V2 family — the resilience policy, the service, one function of such
/// a service, the system and one user journey of such a system — whose arms are
/// [`resiliencehubv2`]'s. Visible to the rest of this service's state because that module names
/// the five types it serves and the attributes each publishes, and the catalogue of declarable
/// types, the naming rules, the return-value catalogue and the pre-deployment property
/// validation each key their entries for them by those names.
pub(crate) mod resiliencehubv2;
use resiliencehubv2::{
    create_resiliencehubv2_resource, delete_resiliencehubv2_resource,
    describe_resiliencehubv2_resource, resiliencehubv2_provisioner_for,
    retag_resiliencehubv2_resource, update_resiliencehubv2_resource,
};

/// The Amazon DataZone family — the governance domain, the project, the environment profile
/// and the project profile — whose arms are [`datazone_resources`]'s. Visible to the rest of
/// this service's state because that module names the four types it serves, that service's
/// wire identity and the attributes each type publishes, which the catalogue of declarable
/// types, the naming rules, the return-value catalogue and the primary-identifier table each
/// key an entry by.
pub(crate) mod datazone_resources;
use datazone_resources::{
    create_datazone_resource, datazone_domain_readiness, datazone_domain_ready_attributes,
    datazone_domain_removal, delete_datazone_resource, describe_datazone_resource,
    retag_datazone_resource, update_datazone_resource,
};

/// The Amazon VPC Lattice RESOURCE-ACCESS family — the resource gateway, the resource
/// configuration and the two associations — whose arms are [`vpc_lattice_resources`]'s,
/// beside the service-network and subscription arms of [`vpc_lattice`]. Visible to the rest
/// of this service's state because that module names the four types it serves.
pub(in crate::state) mod vpc_lattice_resources;
use vpc_lattice_resources::{
    create_vpc_lattice_resource, delete_vpc_lattice_resource, vpc_lattice_provisioner_for,
};

/// The Amazon Bedrock DATA AUTOMATION family — the blueprint, the data automation project and
/// the data automation library a template declares — whose arms are
/// [`bedrock_data_automation`]'s. Visible to the rest of this service's state because that
/// module names the three types it serves and the ARN attribute each of them publishes, which
/// the catalogue of declarable types, the return-value catalogue and the primary-identifier
/// table each key an entry by.
pub(in crate::state) mod bedrock_data_automation;
use bedrock_data_automation::{
    bedrock_data_automation_provisioner_for, bedrock_data_automation_readiness,
    bedrock_data_automation_ready_attributes, bedrock_data_automation_removal,
    create_bedrock_data_automation, delete_bedrock_data_automation,
    describe_bedrock_data_automation, update_bedrock_data_automation,
};

/// The Amazon Lex V2 types — the bot, the immutable version of one, the alias that points at a
/// version and the resource-based policy attached to a bot or an alias — whose arms are
/// [`lex_bots`]'s. Visible to the rest of this service's state because that module names the
/// types it serves, their ARN forms and the attributes each publishes.
pub(in crate::state) mod lex_bots;
use lex_bots::{
    create_lex_resource, delete_lex_resource, describe_lex_resource, update_lex_resource,
};

/// The Amazon Personalize family — the dataset group, the schema, the dataset of a group and
/// the event tracker a template declares — whose arms are [`personalize_resources`]'s. Visible
/// to the rest of this service's state because that module names the four types it serves, and
/// the catalogue of declarable types, the naming rules and the identity catalogue key their
/// entries for them by those names.
pub(in crate::state) mod personalize_resources;
use personalize_resources::{
    create_personalize_resource, delete_personalize_resource, describe_personalize_resource,
    personalize_provisioner_for,
};

/// The two IAM Access Analyzer types — the analyzer and the archive rule of one — whose arms
/// are [`access_analyzer`]'s. Visible to the rest of this service's state because that module
/// names the two types it serves, the ARN forms they publish and the attributes each of them
/// publishes, which the catalogue of declarable types, the return-value catalogue and the
/// primary-identifier table each key an entry by.
pub(in crate::state) mod access_analyzer;
use access_analyzer::{
    access_analyzer_provisioner_for, create_access_analyzer_resource,
    delete_access_analyzer_resource, describe_access_analyzer_resource,
    retag_access_analyzer_resource, update_access_analyzer_resource,
};

/// The Amazon Location Service family — the geofence collection, the map, the place index, the
/// route calculator, the tracker, the API key and the tracker-to-collection association a
/// template declares — whose arms are [`location_resources`]'s. Visible to the rest of this
/// service's state because that module names the seven types it serves, which the catalogue of
/// declarable types, the naming rules and the identity catalogue each key an entry by.
pub(in crate::state) mod location_resources;
use location_resources::{
    associate_tracker_consumer, create_location_resource, delete_location_resource,
    describe_location_resource, describe_tracker_consumer, disassociate_tracker_consumer,
};

/// The AWS Resource Access Manager family — the resource share a template declares, the
/// customer managed permission it declares and the attachment of one to the other — whose arms
/// are [`ram_resource_sharing`]'s. Visible to the rest of this service's state because that
/// module names the three types it serves, the ARN forms they publish and the attributes each
/// of them publishes, which the catalogue of declarable types, the return-value catalogue and
/// the primary-identifier table each key an entry by.
pub(in crate::state) mod ram_resource_sharing;
use ram_resource_sharing::{
    associate_ram_share_permission, create_ram_permission, create_ram_resource_share,
    delete_ram_permission, delete_ram_resource_share, describe_ram_permission,
    describe_ram_resource_share, describe_ram_share_permission,
    disassociate_ram_share_permission, ram_permission_removal, retag_ram_permission,
    retag_ram_resource_share, update_ram_permission, update_ram_resource_share,
};

/// The AWS Service Catalog CATALOGUE plane — the portfolio a template declares, the product it
/// declares and the membership of the one in the other — whose arms are
/// [`service_catalog`]'s. Visible to the rest of this service's state because that module
/// names the three types it serves, that service's wire identity and the attributes those
/// types publish, which the catalogue of declarable types and the identity catalogue each key
/// an entry by.
pub(in crate::state) mod service_catalog;
use service_catalog::{
    associate_service_catalog_product, create_service_catalog_portfolio,
    create_service_catalog_product, delete_service_catalog_portfolio,
    delete_service_catalog_product, describe_service_catalog_portfolio,
    describe_service_catalog_product, describe_service_catalog_product_association,
    disassociate_service_catalog_product, retag_service_catalog_portfolio,
    retag_service_catalog_product, update_service_catalog_portfolio,
    update_service_catalog_product,
};

/// The five AWS Service Catalog CONSTRAINT types a portfolio governs a product with, whose
/// arms are [`service_catalog_constraints`]'s. Visible for the reason the catalogue plane
/// above is: that module names the five types it serves and which `ConstraintType` each one
/// carries.
pub(in crate::state) mod service_catalog_constraints;
use service_catalog_constraints::{
    create_service_catalog_constraint, delete_service_catalog_constraint,
    describe_service_catalog_constraint, update_service_catalog_constraint,
};

/// The AWS Service Catalog SELF-SERVICE ACTION type and the binding of one to a product
/// version, whose arms are [`service_catalog_service_actions`]'s. Visible for the same reason.
pub(in crate::state) mod service_catalog_service_actions;
use service_catalog_service_actions::{
    associate_service_catalog_service_action, create_service_catalog_service_action,
    delete_service_catalog_service_action, describe_service_catalog_service_action,
    describe_service_catalog_service_action_association,
    disassociate_service_catalog_service_action, update_service_catalog_service_action,
};

/// What the owning service says about a resource's LIFECYCLE PROGRESS — whether a created
/// resource has come up, what it publishes once it has, and whether a deleted one is gone —
/// whose arms are [`lifecycle_progress`]'s: one concern of this catalogue, in a file of its
/// own so this one stays inside the line bound a change may touch.
///
/// Visible to the rest of this service's state because the report every provider makes for a
/// resource that did not stabilize lives here
/// ([`lifecycle_progress::unstabilised_reason`]), and the arms that give up on one are not
/// all in this module.
pub(in crate::state) mod lifecycle_progress;

/// The two Amazon VPC Lattice arms: the service network a stack declares and the access-log
/// subscription of one. Visible to the rest of this service's state because the module is
/// reached only through this catalogue's own arms.
pub(in crate::state) mod vpc_lattice;
use vpc_lattice::*;
/// Applying a CHANGED declaration to a resource the stack ALREADY has — the configuration
/// update and the re-tagging arms of this catalogue — which is the concern beside its create,
/// its lifecycle progress above and its delete, in a file of its own for the same reason.
mod in_place_changes;
/// How each type's resource PROVIDER words and classifies a refusal, which is the per-type
/// half of provisioning beside the calls the arms above make.
mod handler_reporting;
/// CREATING one resource in the service that owns it — the call a declared resource is brought
/// into existence by, and the one question every taggable arm of it asks about the tags
/// CloudFormation propagates — which is the concern beside the three above and the delete
/// below, in a file of its own for the same reason ([`resource_creation`]).
mod resource_creation;
/// WHICH provisioner owns a template resource type: the one catalogue mapping a declared type
/// name onto the arm that provisions it — a file of its own for the reason
/// [`resource_creation`] is one. The module is named for the question it answers rather than
/// for the function, so a `use` of that function from elsewhere in this service's state
/// resolves to the function and not to the module holding it.
#[path = "provisioner/provisioner_for.rs"]
mod owning_provisioner;
pub(in crate::state) use owning_provisioner::provisioner_for;

/// The AWS BUDGETS arms: the budget an `AWS::Budgets::Budget` declares and the budget action
/// an `AWS::Budgets::BudgetsAction` declares, each created in the service that owns it so a
/// client's own `DescribeBudget`, `DescribeBudgets`, `DescribeBudgetAction` and
/// `DescribeBudgetActionsForBudget` resolve what the stack publishes. Visible to the rest of
/// this service's state because the catalogue of declarable types, the naming rules and the
/// replacement catalogue each key an entry for these two types.
pub(in crate::state) mod budgets;
/// DELETING one resource from the service that owns it — the call a stack's resource stops
/// existing by — which is the concern beside the creates, the in-place changes and the reads
/// above, in a file of its own for the same reason ([`resource_creation`]).
mod resource_deletion;
use budgets::*;

/// Amazon CloudWatch's wire identity, for the ROLLBACK TRIGGER monitoring beside this
/// catalogue ([`super::rollback_triggers`]): that module reads a trigger alarm's state out of
/// the same service this catalogue's `AWS::CloudWatch::*` arms write to, so the signing name
/// and the target prefix are read in ONE place and the two cannot drift apart.
pub(in crate::state) use data_and_storage::{CLOUDWATCH_SIGNING_NAME, CLOUDWATCH_TARGET_PREFIX};
/// The DASHBOARD provider's own put, visible for the same reason the names beside it are: the
/// SDK diagnostic that provider's refusal is quoted in is keyed by the call it named
/// ([`super::provisioning::sdk_diagnostics`]).
pub(in crate::state) use data_and_storage::PUT_DASHBOARD;
/// Amazon Data Firehose's own signing name, visible to the rest of this service's state for
/// the same reason Amazon Kinesis Data Streams' below is: the SDK diagnostic a provider of its
/// one type quotes is keyed by it ([`super::provisioning::sdk_diagnostics`]).
pub(in crate::state) use data_and_storage::FIREHOSE_SIGNING_NAME;
/// Amazon Kinesis Data Streams' own signing name, visible to the rest of this service's state
/// because the SDK diagnostic a provider of one of its types quotes is keyed by it
/// ([`super::provisioning::sdk_diagnostics`]).
pub(in crate::state) use data_and_storage::KINESIS_SIGNING_NAME;

/// Amazon SageMaker AI's wire identity, for the STUDIO types provisioned beside this catalogue
/// ([`super::provisioning::sagemaker_studio`]): that module calls the same control plane this
/// catalogue's own `AWS::SageMaker::*` arms call, so the signing name and the target prefix are
/// read in ONE place and the two cannot drift apart.
pub(in crate::state) use application_services::{SAGEMAKER_SIGNING_NAME, SAGEMAKER_TARGET_PREFIX};

/// AWS WAF's own signing name, visible to the rest of this service's state for the reason
/// Amazon Kinesis Data Streams' above is: the SDK diagnostic a provider of one of its types
/// quotes is keyed by it ([`super::provisioning::sdk_diagnostics`]), so the name the calls are
/// made under and the name that table is keyed by are read in ONE place.
pub(in crate::state) use application_services::WAFV2_SIGNING_NAME;

/// Amazon ECS's own signing name, visible to the rest of this service's state for the same
/// reason AWS WAF's above is: the SDK diagnostic a provider of one of its types quotes is keyed
/// by it ([`super::provisioning::sdk_diagnostics`]), so the name the calls are made under and
/// the name that table is keyed by are read in ONE place.
pub(in crate::state) use application_services::ECS_SIGNING_NAME;

/// AWS Fault Injection Service's own signing name, visible to the rest of this service's state
/// for the same reason the two above are: the SDK diagnostic a provider of one of its types
/// quotes is keyed by it ([`super::provisioning::sdk_diagnostics`]), so the name the calls are
/// made under and the name that table is keyed by are read in ONE place.
pub(in crate::state) use application_services::FIS_SIGNING_NAME;

/// The STATIC-WEBSITE configuration an `AWS::S3::Bucket` declares, read by the per-type
/// provider's UPDATE half beside this catalogue ([`super::provisioning::s3_bucket`]): the
/// create and a changed declaration send the SAME translated request, so the template's
/// spelling is read in ONE place and the two halves cannot drift apart.
pub(in crate::state) use data_and_storage::{declared_website_configuration, WEBSITE_CONFIGURATION};

/// The four ADDRESSES an `AWS::S3::Bucket` publishes as its return values, read beside the arm
/// that creates the bucket and reports them: the naming rules that resolve an `Fn::GetAtt` of one
/// before the bucket exists ([`super::template::return_values`]) read the same rule, so a stack
/// cannot publish two different addresses for one bucket.
pub(in crate::state) use data_and_storage::{s3_bucket_address_attributes, s3_bucket_arn};

/// The TRANSFER ACCELERATION state and the SERVER ACCESS LOGGING an `AWS::S3::Bucket` declares,
/// read by that same UPDATE half and by the schema catalogue that judges which members those
/// containers have at all ([`super::provisioning::model_validation`]): the create and a changed
/// declaration send the SAME translated request, and the member names are read in ONE place, so
/// the halves cannot drift apart.
pub(in crate::state) use data_and_storage::{
    declared_accelerate_configuration, declared_logging_status, ACCELERATE_CONFIGURATION,
    DESTINATION_BUCKET_NAME, LOGGING_CONFIGURATION, LOG_FILE_PREFIX, TARGET_OBJECT_KEY_FORMAT,
};

/// The CROSS-ORIGIN configuration an `AWS::S3::Bucket` declares, read by that same UPDATE half
/// for the same reason: the create and a changed declaration send the SAME translated rule set,
/// so the template's spelling is read in ONE place.
pub(in crate::state) use data_and_storage::{
    declared_cors_configuration, CORS_CONFIGURATION, CORS_RULES, CORS_RULE_ID,
};

/// The AWS Glue DataBrew family — the dataset, the recipe, the ruleset, the schedule, the
/// project and the job a template declares — whose arms are [`databrew_resources`]'s. Visible
/// to the rest of this service's state because all six types' own NAMES live there, beside the
/// arms that provision them, and the replacement rules key their entries for them by those
/// names.
pub(in crate::state) mod databrew_resources;
use databrew_resources::{
    create_databrew_resource, delete_databrew_resource, describe_databrew_resource,
    retag_databrew_resource, update_databrew_resource,
};

/// Applying a CHANGED declaration to a CodeDeploy resource the stack already has, and
/// reconciling the tags one carries — the in-place half of the three `AWS::CodeDeploy::*`
/// types whose create, delete and read arms live beside the rest of the certificate and
/// delivery families ([`network_and_delivery::certificates_and_dns`]).
mod codedeploy_in_place;
use codedeploy_in_place::{
    retag_codedeploy_application, retag_codedeploy_deployment_group,
    update_codedeploy_application, update_codedeploy_deployment_group,
};
