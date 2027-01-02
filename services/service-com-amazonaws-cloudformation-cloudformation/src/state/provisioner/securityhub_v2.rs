// SPDX-License-Identifier: CC0-1.0

//! The SECURITY HUB V2 resources a stack declares: `AWS::SecurityHub::HubV2`,
//! `AWS::SecurityHub::AggregatorV2` and `AWS::SecurityHub::AutomationRuleV2`, each created
//! in Security Hub itself through that service's own V2 control plane and removed by its
//! own delete.
//!
//! One file of [`super`]'s per-type arms and of its catalogue, dispatched to by its
//! `Provisioner::SecurityHubV2` variant, which carries which of the three the declaration
//! is ([`Resource`]).
//!
//! Every call rides the in-process transport a `restJson1` service is reached on
//! ([`call_rest_json_named`], each on the URI that operation's own `@http` binding declares,
//! signed for that model's `sigv4Name` `securityhub`), so a resource a stack creates is the
//! same resource a client's own call would have created and that service's own
//! `DescribeSecurityHubV2`, `GetAggregatorV2`, `GetAutomationRuleV2` and
//! `ListAutomationRulesV2` report it.
//!
//! A property of one of these types is the member of the SAME name on the call it is
//! carried onto — Security Hub spells its own members in upper camel case, which is how a
//! template spells a property — so the evaluated property document IS the request, passed
//! through as it came. The one member that needs touching is a rule's `RuleOrder`: the API
//! types it as a number (`RuleOrderValueV2`), and a template states a value either in JSON's
//! own spelling or as the TEXT a parameter reference resolves to, so it is read in the one
//! spelling the member takes before the request is sent ([`declared_number`]).
//!
//! Each type's identity is SECURITY HUB's rather than anything a naming rule could compute:
//! the subscription answers the `hubv2/default` ARN of the account and Region, the aggregator
//! and the rule each answer an ARN that service minted, and those ARNs are what each type's
//! `Ref` returns and what every later call on the resource takes. So each is read off the
//! create's own answer and becomes the resource's physical id
//! ([`super::super::template::identity_is_service_assigned`] names all three).
//!
//! A rule publishes the two INSTANTS of its own clock beside its identity, which the create
//! does not answer: `CreateAutomationRuleV2` reports the `RuleArn` and the `RuleId` only, so
//! the instants are read back off that service's own `GetAutomationRuleV2` for the rule the
//! create just made — the same read a client would make.
//!
//! There is no UPDATE arm for any of the three: a changed declaration is reported as NOT
//! APPLIED ([`super::in_place_changes::Provisioner::update`]'s `Ok(None)`) until an arm calls
//! that service's own `UpdateAggregatorV2` / `UpdateAutomationRuleV2`, which are still
//! scaffold stubs with their own issues.

use super::*;

/// Which of the three Security Hub V2 resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the three share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::SecurityHub::HubV2` — the subscription the V2 service is enabled through.
    HubV2,
    /// `AWS::SecurityHub::AggregatorV2` — the account's cross-Region aggregation.
    AggregatorV2,
    /// `AWS::SecurityHub::AutomationRuleV2` — one automation rule of that subscription.
    AutomationRuleV2,
}

/// The resource-type names of the three, which the registry of recognised types, the
/// return-value catalogue and the primary-identifier table each key an entry by.
///
/// The namespace segment is that service's own CloudFormation namespace
/// (`awsService.cloudFormationName: SecurityHub`), under which it publishes its V2 resource
/// types beside the `AWS::SecurityHub::Hub` of its CSPM surface.
pub const SECURITYHUB_HUB_V2: &str = "AWS::SecurityHub::HubV2";
pub const SECURITYHUB_AGGREGATOR_V2: &str = "AWS::SecurityHub::AggregatorV2";
pub const SECURITYHUB_AUTOMATION_RULE_V2: &str = "AWS::SecurityHub::AutomationRuleV2";

/// Which of the three a resource type names, or `None` for a type this family holds no arm
/// for.
pub(crate) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        SECURITYHUB_HUB_V2 => Some(Resource::HubV2),
        SECURITYHUB_AGGREGATOR_V2 => Some(Resource::AggregatorV2),
        SECURITYHUB_AUTOMATION_RULE_V2 => Some(Resource::AutomationRuleV2),
        _ => None,
    }
}

/// Security Hub's signing name, from its own model (`sigv4Name: securityhub`, which is also
/// its `awsService.arnNamespace`). It speaks `restJson1`, so its calls ride on
/// [`call_rest_json_named`], each naming the operation so a refusal is reported the way that
/// service's own SDK raises it.
pub(super) const SECURITYHUB_SIGNING_NAME: &str = "securityhub";
/// The ARN namespace those identities carry, which is the same name.
pub const SECURITYHUB_ARN_NAMESPACE: &str = "securityhub";

/// Every `Fn::GetAtt` attribute each of the three types publishes, in the sorted order a
/// resource's own attribute map holds them in.
///
/// Each one is a value SECURITY HUB reports for the resource: the subscription's ARN and the
/// instant it was subscribed, the aggregator's ARN and the Region it aggregates into, and the
/// rule's ARN, its identifier and the two instants of its clock.
pub const SECURITYHUB_HUB_V2_ATTRIBUTES: &[&str] = &[
    SECURITYHUB_HUB_V2_ARN_ATTRIBUTE,
    SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE,
];
pub const SECURITYHUB_AGGREGATOR_V2_ATTRIBUTES: &[&str] = &[
    SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE,
    SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE,
];
pub const SECURITYHUB_AUTOMATION_RULE_V2_ATTRIBUTES: &[&str] = &[
    SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE,
    SECURITYHUB_RULE_ARN_ATTRIBUTE,
    SECURITYHUB_RULE_ID_ATTRIBUTE,
    SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE,
];

/// The attribute names themselves, each spelled as the member Security Hub reports it under
/// — which is how each type's own "Return values" section publishes it.
pub const SECURITYHUB_HUB_V2_ARN_ATTRIBUTE: &str = "HubV2Arn";
pub const SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE: &str = "SubscribedAt";
pub const SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE: &str = "AggregatorV2Arn";
pub const SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE: &str = "AggregationRegion";
pub const SECURITYHUB_RULE_ARN_ATTRIBUTE: &str = "RuleArn";
pub const SECURITYHUB_RULE_ID_ATTRIBUTE: &str = "RuleId";
pub const SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
pub const SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE: &str = "UpdatedAt";

/// The resource paths the three ARNs carry before the part that identifies the resource, as
/// that service's own minting builds them (`hubv2/default`, `aggregatorv2/<id>`,
/// `automation-rulev2/<id>`).
pub const SECURITYHUB_HUB_V2_PATH: &str = "hubv2";
pub const SECURITYHUB_AGGREGATOR_V2_PATH: &str = "aggregatorv2";
pub const SECURITYHUB_AUTOMATION_RULE_V2_PATH: &str = "automation-rulev2";

/// The single name the account holds one subscription per Region under, which the hub V2
/// ARN carries in place of a minted identifier.
pub const SECURITYHUB_HUB_V2_NAME: &str = "default";

/// The operations these arms call, as Security Hub's own model names them.
const ENABLE_SECURITY_HUB_V2: &str = "EnableSecurityHubV2";
const DISABLE_SECURITY_HUB_V2: &str = "DisableSecurityHubV2";
const DESCRIBE_SECURITY_HUB_V2: &str = "DescribeSecurityHubV2";
const CREATE_AGGREGATOR_V2: &str = "CreateAggregatorV2";
const GET_AGGREGATOR_V2: &str = "GetAggregatorV2";
const DELETE_AGGREGATOR_V2: &str = "DeleteAggregatorV2";
const CREATE_AUTOMATION_RULE_V2: &str = "CreateAutomationRuleV2";
const GET_AUTOMATION_RULE_V2: &str = "GetAutomationRuleV2";
const DELETE_AUTOMATION_RULE_V2: &str = "DeleteAutomationRuleV2";

/// The URIs those operations are bound to, as each one's own `@http` binding declares them.
/// The three addressed calls take their identifier in a path label, which is appended to the
/// collection below.
const HUB_V2_URI: &str = "/hubv2";
const CREATE_AGGREGATOR_V2_URI: &str = "/aggregatorv2/create";
const GET_AGGREGATOR_V2_URI: &str = "/aggregatorv2/get";
const DELETE_AGGREGATOR_V2_URI: &str = "/aggregatorv2/delete";
const CREATE_AUTOMATION_RULE_V2_URI: &str = "/automationrulesv2/create";
const AUTOMATION_RULES_V2_URI: &str = "/automationrulesv2";

/// The error code Security Hub answers for a V2 resource it does not hold — the modelled 404
/// of its V2 reads and deletes — judged on the CODE and never on a message carrying the
/// request's own values.
const SECURITYHUB_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member `EnableSecurityHubV2` answers the subscription's ARN in, which is also the
/// member `DescribeSecurityHubV2` reports it under.
const HUB_V2_ARN_MEMBER: &str = "HubV2Arn";

/// The member each create takes the resource's tags as. The `TagMap` behind it carries
/// `@length(min: 1, max: 50)`, so an EMPTY map is outside the model: the member travels only
/// when the resource carries tags at all.
const TAGS_MEMBER: &str = "Tags";

/// The member the creates of this plane take an idempotency token in
/// (`CreateAutomationRuleV2$ClientToken` and `CreateAggregatorV2$ClientToken`, each
/// `@idempotencyToken`), which Security Hub requires of the rule's create and which an SDK
/// client supplies on both.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// How many characters that token carries: inside `ClientToken`'s own `@length(min: 1,
/// max: 63)` (`smithy_query(query="shape", shape="ClientToken")`), and
/// lowercase-hexadecimal, which its `@pattern ^[\x21-\x7E]{1,64}$` admits.
const CLIENT_TOKEN_CHARS: usize = 32;

/// The property a rule states its priority in, whose value the API takes as a number.
const RULE_ORDER_PROPERTY: &str = "RuleOrder";

/// Every property of each type these arms carry onto the owning API, so a declaration
/// stating one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
///
/// Each set is that type's own published property set: the subscription carries nothing but
/// its tags, the aggregator the linking mode and the Regions it links, and the rule the
/// members `CreateAutomationRuleV2` declares.
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::HubV2 => &[TAGS_MEMBER],
        Resource::AggregatorV2 => &["LinkedRegions", "RegionLinkingMode", TAGS_MEMBER],
        Resource::AutomationRuleV2 => &[
            "Actions",
            "Criteria",
            "Description",
            RULE_ORDER_PROPERTY,
            "RuleName",
            "RuleStatus",
            TAGS_MEMBER,
        ],
    }
}

/// Create the Security Hub V2 resource a declaration of one of the three types asks for, so
/// a client that deployed the stack reads it back through that service's own reads — and can
/// call `GetAutomationRuleV2`, `ListAutomationRulesV2` or `GetAggregatorV2` with the
/// identifier the stack published — rather than reading nothing back for it.
///
/// The declaration IS the request: every property of these types is the member of the same
/// name on the call it is carried onto, with the declared tags beside the ones CloudFormation
/// gives the resource ([`tags_of`]) as the `TagMap` each create takes.
///
/// The identity is Security Hub's: the ARN it answered becomes this resource's physical id
/// and the value of the type's own ARN attribute, and every other value the type publishes is
/// read off that service's own answer rather than computed here.
pub(super) async fn create_securityhub_v2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, mapped_properties(resource_kind))?;
    let mut request = declared_request(resource, resource_kind);
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    // The idempotency token the create declares, which Security Hub requires of the rule's:
    // derived from what this create ASKS FOR, so a retried provisioning step asks for the
    // resource the first attempt did rather than a second one.
    if carries_an_idempotency_token(resource_kind) {
        request.insert(
            CLIENT_TOKEN_MEMBER.to_string(),
            Value::String(crate::state::create_idempotency_token(
                resource,
                CLIENT_TOKEN_CHARS,
            )),
        );
    }
    let answered = call_securityhub(
        ctx,
        region,
        create_operation(resource_kind),
        "POST",
        create_uri(resource_kind),
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(identity) = reported_text(&answered, identity_member(resource_kind)) else {
        // There would be no handle a client could call that service with, and nothing for
        // the stack to publish, so this is a FAILED create rather than a created resource
        // with a physical id this module invented.
        return Err(answered_without(
            resource_kind,
            identity_member(resource_kind),
        ));
    };
    let mut attributes = reported_attributes(&answered, answered_attributes(resource_kind));
    // A value the type publishes that the create does NOT answer is read back off that
    // service's own record of the resource the create just made — the same read a client
    // would make: the subscription's `SubscribedAt` and the two instants of a rule's clock.
    if let Some(read_back) = read_back(resource_kind, &identity) {
        let read =
            call_securityhub(ctx, region, read_back.operation, "GET", &read_back.uri, None).await?;
        for (attribute, reported) in reported_attributes(&read, read_back.attributes) {
            attributes.insert(attribute, read_back.rendering.publish(&reported));
        }
    }
    Ok(Created {
        physical_resource_id: Some(identity),
        attributes,
    })
}

/// Remove the Security Hub V2 resource a stack created, by the identity it was created under
/// — this resource's physical id.
///
/// A resource that service no longer holds (its modelled 404) is already in the state the
/// delete asks for, so the removal succeeds. Disabling the subscription takes the V2
/// resources that lived inside it with it, which is why a stack that declares the
/// subscription beside a rule removes them in dependency order.
pub(super) async fn delete_securityhub_v2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let (operation, uri) = match resource_kind {
        Resource::HubV2 => (DISABLE_SECURITY_HUB_V2, HUB_V2_URI.to_string()),
        Resource::AggregatorV2 => (
            DELETE_AGGREGATOR_V2,
            aggregator_v2_uri(DELETE_AGGREGATOR_V2_URI, physical_resource_id),
        ),
        Resource::AutomationRuleV2 => (
            DELETE_AUTOMATION_RULE_V2,
            automation_rule_v2_uri(physical_resource_id),
        ),
    };
    match call_securityhub(ctx, region, operation, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == SECURITYHUB_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Security Hub reports it, for drift detection.
///
/// `None` is what a READ reports for a resource that service no longer holds, which
/// [`Provisioner::actual_configuration`] reports as `DELETED`.
///
/// What each read carries is what that service publishes for the resource: the subscription's
/// own read reports no property of the type at all (its one property is the tag set, which
/// `DescribeSecurityHubV2` does not report), so a subscription that read still answers for is
/// reported as holding no property evidence — a property the actual document does not carry
/// is not evidence of anything ([`super::drift`]). The aggregator's and the rule's reads carry
/// the properties their declarations state, so those are reported under the names the type
/// declares them by.
pub(super) async fn describe_securityhub_v2_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (operation, uri) = match resource_kind {
        Resource::HubV2 => (DESCRIBE_SECURITY_HUB_V2, HUB_V2_URI.to_string()),
        Resource::AggregatorV2 => (
            GET_AGGREGATOR_V2,
            aggregator_v2_uri(GET_AGGREGATOR_V2_URI, physical_resource_id),
        ),
        Resource::AutomationRuleV2 => (
            GET_AUTOMATION_RULE_V2,
            automation_rule_v2_uri(physical_resource_id),
        ),
    };
    let answered = match call_securityhub(ctx, region, operation, "GET", &uri, None).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == SECURITYHUB_RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut actual = Map::new();
    for property in reported_properties(resource_kind) {
        if let Some(value) = answered.get(*property) {
            actual.insert((*property).to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(actual)))
}

/// The declaration as the owning call takes it: every property of the type but its tags,
/// under the member of the same name, with a rule's priority in the spelling the wire takes
/// it in.
///
/// The tag set is left out here: it is merged with the tags CloudFormation propagates and
/// carried as the `TagMap` each create takes ([`create_securityhub_v2_resource`]).
fn declared_request(resource: &StoredResource, resource_kind: Resource) -> Map<String, Value> {
    let mut request = Map::new();
    let Some(properties) = resource.properties.as_object() else {
        return request;
    };
    for property in mapped_properties(resource_kind) {
        if *property == TAGS_MEMBER {
            continue;
        }
        let Some(value) = properties.get(*property) else {
            continue;
        };
        let carried = if *property == RULE_ORDER_PROPERTY {
            // A value already in the wire's own spelling is left exactly as it came, and so
            // is one that is no number at all: the owning operation's own validation is what
            // refuses that, rather than this dropping it.
            declared_number(value).unwrap_or_else(|| value.clone())
        } else {
            value.clone()
        };
        request.insert((*property).to_string(), carried);
    }
    request
}

/// Call one operation of Security Hub on the `restJson1` wire its model declares, naming the
/// operation so a refusal is reported the way that service's own SDK raises it.
async fn call_securityhub(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        SECURITYHUB_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

/// The operation and the URI each type's CREATE is bound to.
fn create_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::HubV2 => ENABLE_SECURITY_HUB_V2,
        Resource::AggregatorV2 => CREATE_AGGREGATOR_V2,
        Resource::AutomationRuleV2 => CREATE_AUTOMATION_RULE_V2,
    }
}

fn create_uri(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::HubV2 => HUB_V2_URI,
        Resource::AggregatorV2 => CREATE_AGGREGATOR_V2_URI,
        Resource::AutomationRuleV2 => CREATE_AUTOMATION_RULE_V2_URI,
    }
}

/// Whether the create of `resource_kind` declares the idempotency token above.
///
/// The two V2 creates do (`@idempotencyToken` on each one's `ClientToken`) and the
/// subscription's `EnableSecurityHubV2` declares no such member, so nothing is sent for it
/// there: a member the input does not declare is not one this plane can carry.
fn carries_an_idempotency_token(resource_kind: Resource) -> bool {
    match resource_kind {
        Resource::HubV2 => false,
        Resource::AggregatorV2 | Resource::AutomationRuleV2 => true,
    }
}

/// The member a create answers the identity every later call on the resource takes.
fn identity_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::HubV2 => HUB_V2_ARN_MEMBER,
        Resource::AggregatorV2 => SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE,
        Resource::AutomationRuleV2 => SECURITYHUB_RULE_ARN_ATTRIBUTE,
    }
}

/// The attributes the type publishes that the CREATE's own answer carries, each read off that
/// answer.
fn answered_attributes(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::HubV2 => &[(SECURITYHUB_HUB_V2_ARN_ATTRIBUTE, HUB_V2_ARN_MEMBER)],
        Resource::AggregatorV2 => &[
            (
                SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE,
                SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE,
            ),
            (
                SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE,
                SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE,
            ),
        ],
        Resource::AutomationRuleV2 => &[
            (SECURITYHUB_RULE_ARN_ATTRIBUTE, SECURITYHUB_RULE_ARN_ATTRIBUTE),
            (SECURITYHUB_RULE_ID_ATTRIBUTE, SECURITYHUB_RULE_ID_ATTRIBUTE),
        ],
    }
}

/// The two instants a rule publishes, which only its own READ carries.
const RULE_INSTANT_ATTRIBUTES: &[(&str, &str)] = &[
    (
        SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE,
        SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE,
    ),
    (
        SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE,
        SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE,
    ),
];

/// The instant the subscription publishes, which only its own READ carries.
const HUB_V2_SUBSCRIBED_AT_ATTRIBUTES: &[(&str, &str)] = &[(
    SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE,
    SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE,
)];

/// How the value a read carries is PUBLISHED as the type's attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rendering {
    /// Exactly as the owning service reported it. That is what a value the service's own
    /// model types as TEXT carries: the string it wrote IS the value, so a client comparing
    /// the stack's attribute against that service's own read compares one string with itself
    /// (`DescribeSecurityHubV2Response$SubscribedAt` is an `IsoString`).
    AsReported,
    /// As CloudFormation publishes an INSTANT: ISO 8601 UTC with exactly three fractional
    /// digits ([`published_instant`]). That is what a value the service's own model types as
    /// a TIMESTAMP carries, which a client reads as an instant rather than as the text it
    /// travelled in (`GetAutomationRuleV2Response$CreatedAt` is a `Timestamp`).
    AsInstant,
}

impl Rendering {
    /// `reported` as this rendering publishes it.
    fn publish(self, reported: &str) -> String {
        match self {
            Self::AsReported => reported.to_string(),
            Self::AsInstant => published_instant(reported),
        }
    }
}

/// The READ one type's create has to make to report every value the type publishes.
struct ReadBack {
    /// The operation that read is, as Security Hub's own model names it.
    operation: &'static str,
    /// The URI it is bound to, with the resource it addresses.
    uri: String,
    /// The attributes that read carries, each paired with the member it is read from.
    attributes: &'static [(&'static str, &'static str)],
    /// How those values are published.
    rendering: Rendering,
}

/// The read `resource_kind`'s create has to make, or `None` for a type whose create answers
/// every value the type publishes.
fn read_back(resource_kind: Resource, identity: &str) -> Option<ReadBack> {
    match resource_kind {
        Resource::HubV2 => Some(ReadBack {
            operation: DESCRIBE_SECURITY_HUB_V2,
            uri: HUB_V2_URI.to_string(),
            attributes: HUB_V2_SUBSCRIBED_AT_ATTRIBUTES,
            rendering: Rendering::AsReported,
        }),
        Resource::AggregatorV2 => None,
        Resource::AutomationRuleV2 => Some(ReadBack {
            operation: GET_AUTOMATION_RULE_V2,
            uri: automation_rule_v2_uri(identity),
            attributes: RULE_INSTANT_ATTRIBUTES,
            rendering: Rendering::AsInstant,
        }),
    }
}

/// The properties the owning service's own read reports back under the names the type
/// declares them by, for drift detection.
fn reported_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        // `DescribeSecurityHubV2` reports the subscription's ARN, the instant it was created
        // and its features — no property of the type, whose one property is the tag set.
        Resource::HubV2 => &[],
        Resource::AggregatorV2 => &["LinkedRegions", "RegionLinkingMode"],
        Resource::AutomationRuleV2 => &[
            "Description",
            RULE_ORDER_PROPERTY,
            "RuleName",
            "RuleStatus",
        ],
    }
}

/// The URI one addressed aggregator call is bound to: the collection the operation declares,
/// then the aggregator's ARN as its GREEDY `@httpLabel`.
///
/// The ARN is percent-escaped ([`percent_encoded`]) so its own `:` and `/` reach that
/// operation as one label rather than as further path structure.
fn aggregator_v2_uri(collection: &str, aggregator_v2_arn: &str) -> String {
    format!("{collection}/{}", percent_encoded(aggregator_v2_arn))
}

/// The URI one addressed rule call is bound to: the collection those operations declare, then
/// the rule's ARN as the single `@httpLabel` they take it in, escaped for the same reason.
fn automation_rule_v2_uri(identifier: &str) -> String {
    format!(
        "{AUTOMATION_RULES_V2_URI}/{}",
        percent_encoded(identifier)
    )
}

/// The failure for a create that answered without the member the stack has to publish: there
/// would be no handle a client could call that service with, so the resource FAILED rather
/// than having been created.
fn answered_without(resource_kind: Resource, member: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!(
            "{} answered no {member}",
            create_operation(resource_kind)
        ),
    }
}
