// SPDX-License-Identifier: CC0-1.0

//! The GATEWAYS this account holds: the record `CreateGateway` wrote, and the one
//! projection every gateway read reports it through.
//!
//! `CreateGateway`: "A gateway defines and dynamically manages ingress paths for your Amazon
//! ECS services, handling traffic routing and infrastructure across multiple services while
//! optimizing infrastructure usage." It is a gateway of the ACCOUNT rather than of a cluster
//! — "The name must be unique within your account" — so the store holds one entry per name,
//! exactly as it holds one cluster per cluster name.
//!
//! Two things are settled here rather than in a handler, so every operation that reads a
//! gateway reports the same gateway:
//!
//! * the create RESOLVES the configuration it is given — each member the request leaves out
//!   takes the value its own model doc documents as the default — so a read reports the
//!   configuration the gateway RUNS rather than the half of it a request happened to spell;
//! * `accessType` is DERIVED from the resolved scheme (`Gateway$accessType`: "The gateway
//!   derives this value from its scheme when you create the gateway, and the value is
//!   immutable"), so it is never taken from a request.
//!
//! A created gateway manages nothing yet: "The load balancers and other infrastructure that a
//! gateway manages aren't created until a service in an associated cluster begins using the
//! gateway", which is what [`GatewayRecord::allocated_albs`] counts.

use ::std::time::{Duration, SystemTime};

use ::aws_smithy_types::DateTime;

use crate::ops::types::{
    DescribeGatewayAlbConfiguration, DescribeGatewayConfiguration, Gateway, GatewayConfiguration,
    GatewayElbNetworkConfiguration, GatewaySummary, HostSharedAlbConfiguration, Tag,
    UpdateGatewayConfiguration, UpdateGatewayInput,
};

use super::{
    member_name_pattern_violation, reported_instant, uuid_from_sequence,
    ComAmazonawsEcsAmazonec2containerservicev20141113State, GatewayElbPlacement, ARN_NAMESPACE,
};

/// The CLUSTER ASSOCIATIONS a gateway holds, and the lifecycle the two association operations
/// and the clock move them through.
mod cluster_associations;
pub use cluster_associations::*;

/// The resource-type segment a gateway's ARN carries.
pub const GATEWAY_RESOURCE_TYPE: &str = "gateway";

/// The member a request names the gateway it creates by, as the refusals of that name report
/// it (`CreateGatewayRequest$name`).
pub const GATEWAY_NAME_MEMBER: &str = "name";

/// The member a gateway listing asks for a page size through.
pub const GATEWAY_PAGE_SIZE_MEMBER: &str = "maxResults";

/// The inclusive range a gateway listing's page size lies in — every gateway listing's
/// `maxResults`: "The maximum number of results that the operation returns in a single page.
/// The default is 100", so one result is the smallest page and the documented default is the
/// largest.
pub const MIN_GATEWAY_PAGE_SIZE: i32 = 1;
pub const MAX_GATEWAY_PAGE_SIZE: i32 = 100;

/// The refusal a gateway listing's `maxResults` outside that range earns, or `None` for one
/// inside it.
///
/// RECORDED wording of this surface: the member as the MODEL spells it and both bounds in one
/// sentence, at either end — against the two sentences the long-standing listings of this API
/// name the bound they crossed in ([`super::page_size_bound_violation`]). The gateway listings
/// answer it as the `ClientException` it is, which is why the sentence lives beside the rest of
/// this surface's refusals rather than with theirs.
pub fn gateway_page_size_violation(max_results: i32) -> Option<String> {
    (!(MIN_GATEWAY_PAGE_SIZE..=MAX_GATEWAY_PAGE_SIZE).contains(&max_results)).then(|| {
        format!(
            "{GATEWAY_PAGE_SIZE_MEMBER} must be between {MIN_GATEWAY_PAGE_SIZE} and \
             {MAX_GATEWAY_PAGE_SIZE}"
        )
    })
}

/// The member every gateway listing filters by status through.
const GATEWAY_STATUS_FILTER_MEMBER: &str = "status";

/// The value sets the `status` filter of a gateway listing holds its entries to, as the model
/// publishes them (`smithy_query(query="shape",shape="GatewayStatus,GatewayClusterAssociationStatus,GatewayRouteStatus")`)
/// — the statuses of a gateway, of a gateway's association with a cluster, and of a gateway
/// route.
///
/// What tells such a filter from the `status` of another resource of this API, whose own
/// listing words that refusal in its own way.
const GATEWAY_STATUS_FILTER_SETS: [&[&str]; 3] = [
    &[
        GATEWAY_ACTIVE,
        GATEWAY_UPDATE_IN_PROGRESS,
        GATEWAY_UPDATE_COMPLETE,
        "UPDATE_FAILED",
        GATEWAY_DELETED,
    ],
    &["ACTIVE", "DISASSOCIATING", "INACTIVE"],
    &[
        "ACTIVE",
        "CREATE_IN_PROGRESS",
        "CREATE_FAILED",
        "UPDATE_IN_PROGRESS",
        "UPDATE_FAILED",
        "DELETE_IN_PROGRESS",
        "DELETE_FAILED",
    ],
];

/// `ClientException$message` for a gateway listing's `status` filter carrying a value its own
/// enum does not publish, and `None` for any other member outside an enum's set.
///
/// RECORDED wording: the fixed words and the value the request carried, naming neither the
/// member nor the values it does accept — a FILTER that names no status selects nothing, which
/// is the client's own doing rather than a parameter this service can act on, so this surface
/// answers it as a `ClientException`.
pub fn gateway_status_filter_message(
    member_path: &str,
    value: &str,
    accepted: &[String],
) -> Option<String> {
    if super::member_named(member_path) != GATEWAY_STATUS_FILTER_MEMBER {
        return None;
    }
    let of_this_surface = GATEWAY_STATUS_FILTER_SETS
        .iter()
        .any(|published| publishes_exactly(published, accepted));
    of_this_surface.then(|| format!("Invalid status filter value: {value}"))
}

/// Whether `accepted` is exactly the set `published` names, in whatever order the model
/// declares them.
fn publishes_exactly(published: &[&str], accepted: &[String]) -> bool {
    published.len() == accepted.len()
        && published
            .iter()
            .all(|value| accepted.iter().any(|named| named == value))
}

/// How many gateways this emulator holds. EMULATOR-CHOSEN, so a caller cannot grow the
/// in-memory store without limit — the figure [`super::MAX_CLUSTERS`] is chosen for.
pub const MAX_GATEWAYS: usize = 64;

/// How many DELETED gateways this emulator still remembers having held
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::deleted_gateways`]). THIS NUMBER
/// IS EMULATOR-CHOSEN, bounded like the gateways themselves, so a caller creating and deleting
/// without end cannot grow the store without end.
pub const MAX_DELETED_GATEWAYS: usize = MAX_GATEWAYS;

/// How many gateway names ONE listing may filter by — `ListGatewaysRequest$names`: "You can
/// specify up to 10 names."
pub const MAX_LIST_GATEWAY_NAMES: usize = 10;

/// How Amazon ECS names that filter in the refusal of a request carrying more names than the
/// member documents ([`super::at_most_items_message`]): the entries the member's own doc calls
/// them ("The gateway names to filter the results by"), as every other caller-sized list of
/// names of this API is named in its own refusal.
pub const GATEWAY_NAMES_FILTER: &str = "gateway names";

/// `GatewayStatus` of a gateway that is there and serving: "CreateGateway is a synchronous
/// operation and the gateway is returned with a status of ACTIVE."
pub const GATEWAY_ACTIVE: &str = "ACTIVE";

/// `GatewayStatus` of a gateway whose delete has been carried out —
/// `DeleteGatewayResponse$status`: "After a successful delete, the status is DELETED." The
/// delete is synchronous, so this is the status the DELETE itself reports and no read after it
/// does: the gateway is gone, and reading it answers that it is not found.
pub const GATEWAY_DELETED: &str = "DELETED";

/// `GatewayStatus` of a gateway an accepted update is still being applied to —
/// `UpdateGateway`: "UpdateGateway is an asynchronous operation: the changes are applied to
/// each load balancer the gateway manages, and the gateway reports a status of
/// UPDATE_IN_PROGRESS until the update completes", and `UpdateGatewayResponse$status`: "After
/// a successful update request, the status is UPDATE_IN_PROGRESS."
pub const GATEWAY_UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";

/// `GatewayStatus` of a gateway whose update has been applied —
/// `GatewayStatus$UPDATE_COMPLETE`: "The update to the gateway completed successfully." The
/// terminal status of an update a client polls for.
pub const GATEWAY_UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// How long a gateway stays [`GATEWAY_UPDATE_IN_PROGRESS`] before the update it reports is
/// complete.
///
/// EMULATOR-CHOSEN: the model states the lifecycle but no duration for it ("the changes are
/// applied to each load balancer the gateway manages"), so this is the span of a transition the
/// clock owes — long enough that a client calling straight after the update is answered about a
/// gateway whose update is still under way. Stored as a due instant and compared, never slept
/// on.
pub const GATEWAY_UPDATE_SPAN: Duration = Duration::from_secs(3);

/// The two `GatewayElbScheme` values, as the model spells them.
pub const GATEWAY_SCHEME_INTERNET_FACING: &str = "internet-facing";
pub const GATEWAY_SCHEME_INTERNAL: &str = "internal";

/// The scheme a `hostSharedAlb` configuration that names none takes —
/// `HostSharedAlbConfiguration$scheme`: "The default is `internet-facing`."
pub const DEFAULT_GATEWAY_SCHEME: &str = GATEWAY_SCHEME_INTERNET_FACING;

/// The IP address type one that names none takes, where the placement it runs in can carry
/// it — `GatewayElbNetworkConfiguration$ipAddressType`: "The default is `dualstack`."
pub const DEFAULT_GATEWAY_IP_ADDRESS_TYPE: &str = "dualstack";

/// The IP address type the load balancers of a gateway placed in subnets that carry no IPv6
/// CIDR block run.
///
/// An Application Load Balancer serves IPv6 only where every subnet it is placed in has an
/// IPv6 CIDR block (Elastic Load Balancing User Guide, "IP address type"), so the documented
/// `dualstack` default is not a family such a placement can run: the gateway reports the one
/// its load balancers actually serve ([`resolved_gateway_configuration`]).
pub const IPV4_GATEWAY_IP_ADDRESS_TYPE: &str = "ipv4";

/// The desync mitigation mode one that names none takes —
/// `HostSharedAlbConfiguration$httpDesync`: "The default is `defensive`."
pub const DEFAULT_GATEWAY_HTTP_DESYNC: &str = "defensive";

/// How many load balancers a gateway that names no `maxAlbCount` manages at most —
/// `HostSharedAlbConfiguration$maxAlbCount`: "The default is 10."
pub const DEFAULT_GATEWAY_MAX_ALB_COUNT: i32 = 10;

/// The member that ceiling is carried in, as this surface names a member in its refusals: the
/// way the model spells it.
pub const GATEWAY_MAX_ALB_COUNT_MEMBER: &str = "maxAlbCount";

/// The smallest ceiling a gateway can run under.
///
/// `maxAlbCount` is "the maximum number of Application Load Balancers that the gateway
/// manages", and the infrastructure a gateway manages is what it serves traffic through
/// ("The load balancers and other infrastructure that a gateway manages aren't created until a
/// service in an associated cluster begins using the gateway") — so a ceiling of none is no
/// ceiling a gateway can run under, and a request naming one asks for a gateway Amazon ECS
/// does not serve.
pub const MIN_GATEWAY_MAX_ALB_COUNT: i32 = 1;

/// The refusal a requested `maxAlbCount` below that earns, or `None` for a ceiling a gateway
/// can run under — including the `None` of a request that names none, which takes the
/// documented default.
///
/// One sentence for the create and the update alike, naming the member as the model spells it,
/// as this surface names a member it refuses the value of.
pub fn gateway_max_alb_count_violation(max_alb_count: Option<i32>) -> Option<String> {
    max_alb_count
        .filter(|ceiling| *ceiling < MIN_GATEWAY_MAX_ALB_COUNT)
        .map(|_| {
            format!(
                "{GATEWAY_MAX_ALB_COUNT_MEMBER} must be greater than {}",
                MIN_GATEWAY_MAX_ALB_COUNT - 1
            )
        })
}

/// The `maxAlbCount` a gateway CREATE asks for, and `None` for one that names none.
pub fn requested_gateway_max_alb_count(configuration: &GatewayConfiguration) -> Option<i32> {
    let GatewayConfiguration::hostSharedAlb(requested) = configuration;
    requested.max_alb_count
}

/// The `maxAlbCount` a gateway UPDATE asks for, and `None` for one that names none — which
/// leaves the ceiling the gateway already runs under ("If you don't specify a value, the
/// gateway's existing setting is unchanged").
pub fn updated_gateway_max_alb_count(configuration: &UpdateGatewayConfiguration) -> Option<i32> {
    let UpdateGatewayConfiguration::hostSharedAlb(requested) = configuration;
    requested.max_alb_count
}

/// The ONE port a gateway's load balancer listener uses, and the ONE protocol it speaks —
/// `HostSharedAlbConfiguration$port`: "The port that the load balancer listener uses is 443.
/// The gateway supports only HTTPS at port 443", and `$protocol`: "The protocol for the load
/// balancer listener is `HTTPS`. No other protocol is supported."
pub const GATEWAY_LISTENER_PORT: i32 = 443;
pub const GATEWAY_LISTENER_PROTOCOL: &str = "HTTPS";

/// Whether a gateway a request names no `deletionProtection` for is protected —
/// `CreateGatewayRequest$deletionProtection`: "The default is true."
pub const DEFAULT_GATEWAY_DELETION_PROTECTION: bool = true;

/// Whether such a gateway propagates its tags — `CreateGatewayRequest$propagateTags`: "The
/// default is GATEWAY."
pub const DEFAULT_PROPAGATE_GATEWAY_TAGS: &str = "GATEWAY";

/// The two `AccessType` values, as `Gateway$accessType` reports one.
pub const ACCESS_TYPE_PUBLIC: &str = "PUBLIC";
pub const ACCESS_TYPE_PRIVATE: &str = "PRIVATE";

/// `InvalidParameterException$message` for a `name` that spells no gateway name at all — the
/// recorded wording of that refusal, fixed text naming the member Amazon ECS calls the
/// gateway's name and nothing of the value.
pub const GATEWAY_NAME_REQUIRED_MESSAGE: &str = "GatewayName must be provided.";

/// `InvalidParameterException$message` for an `infrastructureRoleArn` that names no role.
///
/// The wording of the class as this service states it for a role member left blank — the
/// recorded `CreateExpressGatewayService` refusal is "ExecutionRoleArn can not be blank." —
/// with the member this operation hands its role over through. Fixed text: the member at
/// fault is what the caller has to fill in, and it carried nothing to quote back.
pub const INFRASTRUCTURE_ROLE_BLANK_MESSAGE: &str = "InfrastructureRoleArn can not be blank.";

/// `InvalidParameterException$message` for a listener a gateway cannot serve: the model states
/// the rule as one sentence on `HostSharedAlbConfiguration$port`, so the refusal is that
/// sentence — the whole of it fixed, since the rule names both values it allows.
pub const GATEWAY_LISTENER_MESSAGE: &str = "The gateway supports only HTTPS at port 443.";

/// `GatewayNotFoundException$message` for a DELETE that addresses a gateway this account held
/// and has already deleted.
///
/// The template AWS words for that refusal: the fixed text with the identifier the request
/// carried after it — as this service's other delete-time not-found refusals are worded
/// ([`super::daemon_not_found_message`]) — because the gateway it names is not there to report
/// anything else about, and the identifier is the only thing a client can match the refusal
/// back to when it is deleting several gateways at once. Every OTHER gateway operation
/// publishes the one conflated refusal instead ([`GATEWAY_REFERENCE_DENIED_MESSAGE`]): it is
/// the DELETE that tells a gateway this account ended the lifecycle of from one it never held.
pub fn gateway_not_found_message(reference: &str) -> String {
    format!("Gateway not found: {}", reference.trim())
}

/// `AccessDeniedException$message` for a `gateway` reference this account resolves no gateway
/// of its own for.
///
/// ONE sentence covering both a caller that may not act on the gateway and a gateway that is
/// not there, so a refused call tells a caller nothing about what another account holds and a
/// caller cannot probe for gateways it cannot see. RECORDED behaviour of this surface — what a
/// read, an update and a delete of a reference this account resolves nothing for are each
/// answered with — and the same sentence it refuses an association of a gateway with a cluster
/// with ([`crate::service::refusal_wording::gateways`]), which is why it is stated once here.
pub const GATEWAY_REFERENCE_DENIED_MESSAGE: &str = "You are not authorized to perform this \
                                                   operation on the specified gateway, or it \
                                                   does not exist.";

/// `InvalidParameterException$message` for a `CreateGateway` that repeats a name this account
/// holds a gateway under while carrying no token saying it is the same create: the wording of
/// the class for the creates of this service that take a `clientToken`
/// ([`super::SERVICE_CREATION_NOT_IDEMPOTENT_MESSAGE`]), for the resource this one creates.
pub const GATEWAY_CREATION_NOT_IDEMPOTENT_MESSAGE: &str = "Creation of gateway was not idempotent.";

/// `ClientException$message` for a `DeleteGateway` of a gateway whose own deletion protection
/// is still on.
///
/// The gateway carries one control that makes a delete fail safely —
/// `Gateway$deletionProtection`: "Specifies whether deletion protection is enabled for the
/// gateway" — and the model states the precondition on the operation itself ("Before you can
/// delete a gateway, deletion protection must be disabled"). RECORDED wording of that refusal:
/// the whole of it fixed text, naming nothing the request carried, since the gateway the caller
/// named is the gateway it already holds and what it has to change is that gateway's own
/// setting.
pub const GATEWAY_DELETION_PROTECTED_MESSAGE: &str =
    "Gateway has deletion protection enabled. Disable it before deleting.";

/// The member a gateway create and a gateway update carry their type-specific configuration
/// in: the ONE variant `GatewayConfiguration` and `UpdateGatewayConfiguration` declare, and so
/// the segment the validation path of every configuration member of a gateway goes through.
pub const GATEWAY_CONFIGURATION_VARIANT: &str = "hostSharedAlb";

/// The values `PropagateGatewayTags` publishes
/// (`smithy_query(query="shape",shape="PropagateGatewayTags")` -> NONE, GATEWAY).
///
/// It is the one enum a gateway request carries OUTSIDE its configuration, and the set is one
/// no other enum of this API publishes — which is what tells the `propagateTags` of a GATEWAY
/// from the `propagateTags` of a service or a task, whose own enum publishes another set.
pub const PROPAGATE_GATEWAY_TAGS: [&str; 2] = ["NONE", "GATEWAY"];

/// `InvalidParameterException$message` for a request member of the GATEWAY surface whose value
/// is not one its modelled enum publishes, and `None` for a member of any other surface.
///
/// This surface words that refusal from the REQUEST — RECORDED as "Invalid propagateTags
/// 'SERVICE'. Valid values are: [GATEWAY, NONE]": the fixed words, the member as the model
/// spells it, the value the request carried quoted, and the values the member's own enum
/// publishes between brackets, ascending. The older operations of this API state the same
/// condition in their own words ([`super::enum_value_message`]), so this sentence is answered
/// only for the members of this one: those a gateway's configuration holds
/// ([`GATEWAY_CONFIGURATION_VARIANT`]) and the gateway's own `propagateTags`
/// ([`PROPAGATE_GATEWAY_TAGS`]).
pub fn gateway_enum_value_message(
    member_path: &str,
    value: &str,
    accepted: &[String],
) -> Option<String> {
    let in_a_gateway_configuration = member_path
        .split('.')
        .any(|segment| segment == GATEWAY_CONFIGURATION_VARIANT);
    let gateway_tag_propagation = publishes_exactly(&PROPAGATE_GATEWAY_TAGS, accepted);
    if !in_a_gateway_configuration && !gateway_tag_propagation {
        return None;
    }
    let mut ascending: Vec<&str> = accepted.iter().map(String::as_str).collect();
    ascending.sort_unstable();
    Some(format!(
        "Invalid {} '{value}'. Valid values are: [{}]",
        super::member_named(member_path),
        ascending.join(", ")
    ))
}


/// The ARN of a gateway: `arn:aws:ecs:<region>:<account>:gateway/<name>/<id>`.
///
/// The resource segment carries BOTH the name the create asked for and the id this service
/// minted for that gateway ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::next_gateway_id`]),
/// because the name alone is not what identifies the gateway: a name this account freed by
/// deleting its gateway takes another gateway, and the two are different resources. RECORDED
/// behaviour of this surface — the model puts no pattern on `gatewayArn` — and every segment of
/// it is a value of the request or of this store rather than fixed text.
pub fn gateway_arn(region: &str, name: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{GATEWAY_RESOURCE_TYPE}/{name}/{id}"),
    )
}

/// The segment a gateway ARN carries before the gateway's own name.
const GATEWAY_ARN_SEGMENT: &str = ":gateway/";

/// The gateway NAME a `gateway` member refers to: the name as given, or the name segment of a
/// gateway ARN. `DescribeGateway$gateway`: "The name or Amazon Resource Name (ARN) of the
/// gateway", and every other gateway member documents the same two forms — so naming one
/// gateway either way names the same gateway.
///
/// A gateway ARN's resource part is `gateway/<name>/<id>` ([`gateway_arn`]), so the name is the
/// FIRST segment after the resource type and the id that follows it is not part of it.
pub fn gateway_name_from_reference(reference: &str) -> &str {
    let reference = reference.trim();
    match reference.rsplit_once(GATEWAY_ARN_SEGMENT) {
        Some((_, resource)) => match resource.split_once('/') {
            Some((name, _id)) => name,
            None => resource,
        },
        None => reference,
    }
}

/// The refusal a caller-supplied gateway `name` earns, or `None` for one this account could
/// hold a gateway under.
///
/// A value that spells nothing is the member being left blank, which is the refusal the member
/// has its own sentence for ([`GATEWAY_NAME_REQUIRED_MESSAGE`]); anything else is held to the
/// name rule every named resource of this service is held to ("can be up to 255 characters",
/// [`super::RESOURCE_NAME_PATTERN`]).
pub fn requested_gateway_name_violation(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some(GATEWAY_NAME_REQUIRED_MESSAGE.to_string());
    }
    member_name_pattern_violation(GATEWAY_NAME_MEMBER, name)
}

/// The refusal a requested gateway configuration earns for a listener the gateway cannot
/// serve, or `None` when it names the one port and the one protocol the model allows.
///
/// A member the request leaves out is no listener of its own: it takes the value the gateway
/// uses, which is that same port and protocol ([`resolved_gateway_configuration`]).
pub fn gateway_listener_violation(configuration: &GatewayConfiguration) -> Option<&'static str> {
    let GatewayConfiguration::hostSharedAlb(requested) = configuration;
    let port_refused = requested
        .port
        .is_some_and(|port| port != GATEWAY_LISTENER_PORT);
    let protocol_refused = requested
        .protocol
        .as_deref()
        .is_some_and(|protocol| protocol != GATEWAY_LISTENER_PROTOCOL);
    (port_refused || protocol_refused).then_some(GATEWAY_LISTENER_MESSAGE)
}

/// Whether a gateway whose load balancers carry `scheme` is reachable from the internet —
/// `AccessType`: `PUBLIC` is "publicly accessible from the internet", `PRIVATE` is "reachable
/// only from within the VPC", and an `internet-facing` load balancer is the former.
pub fn gateway_access_type(scheme: &str) -> &'static str {
    if scheme == GATEWAY_SCHEME_INTERNAL {
        ACCESS_TYPE_PRIVATE
    } else {
        ACCESS_TYPE_PUBLIC
    }
}

/// The subnets a requested gateway configuration names for the load balancers the gateway
/// manages, and an empty list for one that names none — the list the placement those load
/// balancers run in is resolved from ([`crate::state::gateway_elb_placement`]).
pub fn requested_gateway_subnets(configuration: &GatewayConfiguration) -> Vec<String> {
    let GatewayConfiguration::hostSharedAlb(requested) = configuration;
    requested
        .network_configuration
        .as_ref()
        .and_then(|network| network.subnets.clone())
        .unwrap_or_default()
}

/// The configuration a gateway RUNS, resolved from the one the request asked for: every member
/// it named kept as it named it, and every member it left out filled in with the value that
/// member's own doc documents as the default.
///
/// The listener's port and protocol are the gateway's own rather than the request's — the
/// model states them as facts of the gateway ("The port that the load balancer listener uses
/// is 443", "The protocol for the load balancer listener is `HTTPS`"), and a request naming
/// any other is refused before this runs ([`gateway_listener_violation`]).
///
/// The network configuration is resolved against the account's own network rather than from
/// the request alone, because both of its defaults are properties of WHERE the gateway's load
/// balancers run ([`placement`], read out of Amazon VPC's records by
/// [`crate::state::gateway_elb_placement`]):
///
/// * `subnets` — "The subnets for the load balancers that the gateway manages. The default is
///   the subnets in the default VPC", so a create that names none runs in that network's
///   subnets, and the gateway reports the subnets it runs in;
/// * `ipAddressType` — "The default is `dualstack`", which is the family the load balancers
///   take where that placement can carry IPv6; a placement whose subnets carry no IPv6 CIDR
///   block can only serve IPv4 ([`IPV4_GATEWAY_IP_ADDRESS_TYPE`]), so that is the family the
///   gateway reports. A value the request NAMED is kept whatever the placement is: the
///   default applies only to a member the caller left out.
pub fn resolved_gateway_configuration(
    configuration: &GatewayConfiguration,
    placement: &GatewayElbPlacement,
) -> DescribeGatewayAlbConfiguration {
    let GatewayConfiguration::hostSharedAlb(requested) = configuration;
    let HostSharedAlbConfiguration {
        network_configuration,
        scheme,
        web_acl_arn,
        access_logs,
        port: _,
        protocol: _,
        max_alb_count,
        http_desync,
        test_traffic_rules,
    } = requested.clone();
    let network_configuration = network_configuration.unwrap_or_default();
    let subnets = match network_configuration.subnets {
        Some(named) if !named.is_empty() => named,
        _ => placement.subnets.clone(),
    };
    let default_ip_address_type = if placement.carries_ipv6 {
        DEFAULT_GATEWAY_IP_ADDRESS_TYPE
    } else {
        IPV4_GATEWAY_IP_ADDRESS_TYPE
    };
    DescribeGatewayAlbConfiguration {
        network_configuration: Some(GatewayElbNetworkConfiguration {
            inbound_security_group: network_configuration.inbound_security_group,
            subnets: (!subnets.is_empty()).then_some(subnets),
            ip_address_type: Some(
                network_configuration
                    .ip_address_type
                    .unwrap_or_else(|| default_ip_address_type.to_string()),
            ),
        }),
        scheme: Some(scheme.unwrap_or_else(|| DEFAULT_GATEWAY_SCHEME.to_string())),
        access_logs,
        web_acl_arn,
        port: Some(GATEWAY_LISTENER_PORT),
        protocol: Some(GATEWAY_LISTENER_PROTOCOL.to_string()),
        max_alb_count: Some(max_alb_count.unwrap_or(DEFAULT_GATEWAY_MAX_ALB_COUNT)),
        // Filled by the record it is reported off, which is what counts the load balancers
        // the gateway has actually allocated.
        current_alb_count: None,
        http_desync: Some(http_desync.unwrap_or_else(|| DEFAULT_GATEWAY_HTTP_DESYNC.to_string())),
        test_traffic_rules,
    }
}

/// ONE gateway: the record `CreateGateway` wrote, and what the calls and the clock since have
/// left.
#[derive(Debug, Clone)]
pub struct GatewayRecord {
    pub arn: String,
    /// The id this service minted for THIS gateway, which its [`Self::arn`] ends with: the
    /// gateway's own identifier, distinct from the name a later create can take over
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::next_gateway_id`]).
    pub id: String,
    pub name: String,
    /// `Gateway$status`, which a created gateway is always [`GATEWAY_ACTIVE`] in.
    pub status: String,
    pub infrastructure_role_arn: String,
    pub deletion_protection: bool,
    pub propagate_tags: String,
    /// `Gateway$accessType`, derived from the resolved scheme when the gateway was created and
    /// immutable afterwards ([`gateway_access_type`]).
    pub access_type: String,
    /// The configuration the gateway RUNS ([`resolved_gateway_configuration`]).
    pub configuration: DescribeGatewayAlbConfiguration,
    pub tags: Vec<Tag>,
    /// The `clientToken` the create carried, so a repeat of that create is recognised as the
    /// same one ("If this token matches a previous request, the service ignores the request,
    /// but does not return an error"). `None` for a create that carried none, which is a
    /// create no later call can claim to be a repeat of.
    pub client_token: Option<String>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    /// The instant the update an accepted `UpdateGateway` started is DUE to have been applied
    /// to the load balancers the gateway manages ([`GATEWAY_UPDATE_SPAN`]), and `None` for a
    /// gateway with no update under way.
    ///
    /// The update is ASYNCHRONOUS — "the gateway reports a status of UPDATE_IN_PROGRESS until
    /// the update completes" — so the status the gateway reports is owed to the CLOCK, not to
    /// the next caller ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::advance_gateways`]).
    pub update_due_at: Option<SystemTime>,
    /// How many Application Load Balancers this gateway has allocated — `currentAlbCount`.
    /// ZERO until a service of an associated cluster uses the gateway: "The load balancers and
    /// other infrastructure that a gateway manages aren't created until a service in an
    /// associated cluster begins using the gateway."
    pub allocated_albs: i32,
    /// The CLUSTERS this gateway is associated with, keyed by each cluster's ARN — what
    /// `AssociateGatewayWithCluster` writes and `DisassociateGatewayFromCluster` starts the
    /// removal of ([`cluster_associations`]).
    pub cluster_associations: GatewayClusterAssociations,
}

impl GatewayRecord {
    /// Who manages this gateway (`Gateway$resourceManagementType`, the enum
    /// `ResourceManagementType` this model declares: "CUSTOMER" or "ECS").
    ///
    /// Every gateway this store holds came from `CreateGateway`, the caller's own create, so
    /// it is the customer's ([`super::RESOURCE_MANAGEMENT_CUSTOMER`]) — the same reading this
    /// service gives a service it holds (`ServiceRecord::resource_management_type`), where an
    /// Amazon ECS-managed one comes from a different create. Read by the one projection every
    /// gateway read reports through, so no two reads can disagree about one gateway.
    pub fn resource_management_type(&self) -> &'static str {
        super::RESOURCE_MANAGEMENT_CUSTOMER
    }

    /// The `Gateway` every gateway read reports this record through.
    ///
    /// `statusReason` and `failures` are what a gateway in a FAILURE state carries
    /// (`Gateway$statusReason`: "populated when the gateway is in a failure state, such as
    /// `UPDATE_FAILED`"), and nothing has left this one in one.
    pub fn view(&self) -> Gateway {
        let mut configuration = self.configuration.clone();
        configuration.current_alb_count = Some(self.allocated_albs);
        Gateway {
            gateway_arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            status: Some(self.status.clone()),
            status_reason: None,
            failures: None,
            infrastructure_role_arn: Some(self.infrastructure_role_arn.clone()),
            deletion_protection: Some(self.deletion_protection),
            configuration: Some(DescribeGatewayConfiguration::hostSharedAlb(configuration)),
            access_type: Some(self.access_type.clone()),
            propagate_tags: Some(self.propagate_tags.clone()),
            tags: Some(self.tags.clone()),
            created_at: Some(self.created_at),
            updated_at: Some(self.updated_at),
            resource_management_type: Some(self.resource_management_type().to_string()),
        }
    }

    /// The `GatewaySummary` a gateway LISTING reports this record through — "a summary of a
    /// gateway that is returned by the `ListGateways` operation": the gateway's identity, the
    /// status it is in and the instant it was created, each read off the stored record so a
    /// summary and the [`Self::view`] beside it can never disagree about one gateway.
    pub fn summary(&self) -> GatewaySummary {
        GatewaySummary {
            gateway_arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            status: Some(self.status.clone()),
            created_at: Some(self.created_at),
        }
    }
}

/// Why the DELETE of a gateway is refused before anything of it is removed — the three
/// conditions
/// [`ComAmazonawsEcsAmazonec2containerservicev20141113State::delete_gateway`] tells apart.
///
/// Each is a different answer to the caller: the gateway is there and something about it has to
/// be turned off first, this account held that gateway and has already deleted it, or the
/// reference resolves to no gateway of this account at all — which this surface does not
/// distinguish from a caller that may not see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatewayDeleteRefusal {
    /// The reference names a gateway whose own deletion protection is still on.
    DeletionProtected,
    /// It names a gateway that still holds cluster associations.
    ClusterAssociated,
    /// It names a gateway this account held and whose delete has been carried out.
    AlreadyDeleted,
    /// It resolves to no gateway this account holds and none it has deleted.
    Unresolvable,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Mint the id of ONE gateway: the value that gateway's ARN ends with, spelled as the
    /// hyphenated 36-character identifier Amazon ECS spells an id of this kind in
    /// ([`uuid_from_sequence`]).
    ///
    /// The counter is what makes every gateway of this store carry a distinct id, so two
    /// gateways created under one name — one after the other's delete — are told apart by their
    /// ARNs.
    pub fn next_gateway_id(&mut self) -> String {
        self.next_gateway_seq += 1;
        uuid_from_sequence(self.next_gateway_seq)
    }

    /// The gateway a `gateway` reference names, and `None` for one this account holds none
    /// under — whichever of the two documented forms the reference is spelled in
    /// ([`gateway_name_from_reference`]).
    pub fn gateway(&self, reference: &str) -> Option<&GatewayRecord> {
        self.gateways.get(gateway_name_from_reference(reference))
    }

    /// Whether `reference` names a gateway this account HELD and has deleted.
    ///
    /// What tells a reference to a gateway of this account that was deleted from a reference to
    /// no gateway at all: once the record is gone the two are the same lookup
    /// ([`Self::gateway`] resolves neither), and they are not the same request — one names a
    /// resource whose lifecycle this account ended, the other names none.
    pub fn gateway_was_deleted(&self, reference: &str) -> bool {
        self.deleted_gateways
            .contains_key(gateway_name_from_reference(reference))
    }

    /// Materialise the gateway transitions the clock has already made due, as of `now`: an
    /// update that has been applied reports itself complete, whether or not anybody called to
    /// look.
    ///
    /// "UpdateGateway is an asynchronous operation: ... the gateway reports a status of
    /// UPDATE_IN_PROGRESS until the update completes", and the update completes one
    /// [`GATEWAY_UPDATE_SPAN`] after the call that asked for it — so a client polling
    /// `DescribeGateway` reaches the terminal `UPDATE_COMPLETE` the enum documents.
    pub fn advance_gateways(&mut self, now: SystemTime) {
        for gateway in self.gateways.values_mut() {
            if let Some(due) = gateway.update_due_at {
                if due <= now {
                    gateway.update_due_at = None;
                    gateway.status = GATEWAY_UPDATE_COMPLETE.to_string();
                }
            }
        }
    }

    /// Apply the update `input` asks for to the gateway it names, handing back the record as
    /// the update left it — or `None` when the reference resolves to no gateway of this
    /// account.
    ///
    /// Every member the request names is written and every member it leaves out is left exactly
    /// as it was ("If you don't specify a value, the gateway's existing setting is unchanged"),
    /// and the gateway is left reporting the update as still being applied
    /// ([`GATEWAY_UPDATE_IN_PROGRESS`]) with the instant that application falls due recorded on
    /// it — the status is the CLOCK's from here ([`Self::advance_gateways`]).
    ///
    /// `accessType` is NOT touched: "The gateway derives this value from its scheme when you
    /// create the gateway, and the value is immutable", and the update carries no scheme.
    pub fn update_gateway(
        &mut self,
        input: &UpdateGatewayInput,
        now: SystemTime,
    ) -> Option<GatewayRecord> {
        let name = gateway_name_from_reference(&input.gateway).to_string();
        let gateway = self.gateways.get_mut(&name)?;
        if let Some(role) = input.infrastructure_role_arn.clone() {
            gateway.infrastructure_role_arn = role;
        }
        if let Some(protection) = input.deletion_protection {
            gateway.deletion_protection = protection;
        }
        if let Some(propagate) = input.propagate_tags.clone() {
            gateway.propagate_tags = propagate;
        }
        if let Some(UpdateGatewayConfiguration::hostSharedAlb(requested)) = &input.configuration {
            let held = &mut gateway.configuration;
            if let Some(network) = &requested.network_configuration {
                // The one mutable member of the network configuration
                // (`UpdateGatewayNetworkConfiguration`), written into the configuration the
                // gateway already runs so the subnets and address family the create resolved
                // are not lost by an update that names neither.
                let mut running = held.network_configuration.clone().unwrap_or_default();
                if let Some(group) = network.inbound_security_group.clone() {
                    running.inbound_security_group = Some(group);
                }
                held.network_configuration = Some(running);
            }
            if let Some(max_alb_count) = requested.max_alb_count {
                held.max_alb_count = Some(max_alb_count);
            }
            if let Some(web_acl_arn) = requested.web_acl_arn.clone() {
                held.web_acl_arn = Some(web_acl_arn);
            }
            if let Some(access_logs) = requested.access_logs.clone() {
                held.access_logs = Some(access_logs);
            }
            if let Some(http_desync) = requested.http_desync.clone() {
                held.http_desync = Some(http_desync);
            }
            if let Some(rules) = requested.test_traffic_rules.clone() {
                held.test_traffic_rules = Some(rules);
            }
        }
        gateway.status = GATEWAY_UPDATE_IN_PROGRESS.to_string();
        gateway.update_due_at = Some(now + GATEWAY_UPDATE_SPAN);
        gateway.updated_at = reported_instant(now);
        Some(gateway.clone())
    }

    /// Carry out the DELETE of the gateway `reference` names, handing back the record it
    /// removed, or the reason the delete is refused with nothing removed.
    ///
    /// "DeleteGateway is a synchronous operation. After you delete a gateway, subsequent
    /// requests for it return a GatewayNotFoundException" — so the delete is not a status the
    /// clock later carries out: the record GOES in this call, which is what makes every later
    /// read of that name or ARN answer that there is no such gateway and what takes it out of
    /// every listing. What the account still holds about it is that the name was its own and
    /// that gateway was deleted ([`Self::gateway_was_deleted`]), which is what the delete-time
    /// refusals are told apart by.
    ///
    /// The documented preconditions are answered here rather than in the handler, so whatever
    /// else comes to delete a gateway meets the same ones: "Before you can delete a gateway,
    /// deletion protection must be disabled and the gateway must not have any cluster
    /// associations that are in the ACTIVE or DISASSOCIATING state. If associations exist, the
    /// operation fails; disassociate all clusters first." Both are read off this gateway's own
    /// record — its `deletionProtection` setting and the associations it holds
    /// ([`cluster_associations`]), which are exactly the associations in one of those two
    /// states, since an association whose removal has been carried out is deleted.
    pub fn delete_gateway(
        &mut self,
        reference: &str,
        now: SystemTime,
    ) -> Result<GatewayRecord, GatewayDeleteRefusal> {
        use ::std::collections::hash_map::Entry;

        let name = gateway_name_from_reference(reference).to_string();
        // ONE lookup decides every answer, so the record the delete refuses over and the record
        // it removes cannot be two different readings of this store.
        let removed = match self.gateways.entry(name.clone()) {
            Entry::Occupied(held) if held.get().deletion_protection => {
                return Err(GatewayDeleteRefusal::DeletionProtected)
            }
            Entry::Occupied(held) if !held.get().cluster_associations.is_empty() => {
                return Err(GatewayDeleteRefusal::ClusterAssociated)
            }
            Entry::Occupied(held) => held.remove(),
            Entry::Vacant(_) if self.deleted_gateways.contains_key(&name) => {
                return Err(GatewayDeleteRefusal::AlreadyDeleted)
            }
            Entry::Vacant(_) => return Err(GatewayDeleteRefusal::Unresolvable),
        };
        self.record_gateway_deleted(name, now);
        Ok(removed)
    }

    /// Record that the delete of the gateway held under `name` has been CARRIED OUT, as of
    /// `at`.
    ///
    /// Bounded by [`MAX_DELETED_GATEWAYS`]: once the bound is reached the entry whose delete was
    /// carried out longest ago is dropped, because the newest deletes are the ones a client is
    /// still making calls about.
    fn record_gateway_deleted(&mut self, name: String, at: SystemTime) {
        self.deleted_gateways.insert(name, at);
        while self.deleted_gateways.len() > MAX_DELETED_GATEWAYS {
            let Some(oldest) = self
                .deleted_gateways
                .iter()
                .min_by_key(|(name, at)| (*at, name.as_str()))
                .map(|(name, _)| name.clone())
            else {
                break;
            };
            self.deleted_gateways.remove(&oldest);
        }
    }
}
