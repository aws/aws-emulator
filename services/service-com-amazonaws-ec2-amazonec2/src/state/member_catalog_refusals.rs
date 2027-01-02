// SPDX-License-Identifier: CC0-1.0

//! EC2's own code and sentence for a value outside the catalog ONE member publishes.
//!
//! A value the model's enum rules reject is refused twice over in this service: by the
//! boundary's constraint walk, before a handler runs (`crate::service::parameter_refusals`),
//! and by the handler itself for a member it resolves against a catalog
//! ([`super::requested_word`]). EC2 answers such a refusal with the code and the sentence it
//! words for THAT PARAMETER — not with a model-constraint code over a clause that states the
//! whole value set — so the code and the sentence live here, in the one place both sides of
//! dispatch read them, and a caller reads one refusal whichever side found the value.
//!
//! ## What a refusal is keyed on
//!
//! The parameter is named by its MEMBER together with the member's own value set: the walk
//! reports a refused enum value as the value set it failed rather than as the shape that
//! declared it, and several unrelated members of this model publish the same two words
//! (`optional | required` names an IMDS token requirement on one member and a key-exchange
//! requirement on another), so neither half identifies a parameter on its own. Keyed on the
//! pair, every member of this model that names the same thing — a launch's metadata options
//! and the modify of one instance's, a launch template's data and the launch that reads it —
//! is refused in the same words, and nothing here keys on the OPERATION that carried the
//! value.
//!
//! A member whose EC2 wording this service has not recorded answers `None`, which keeps the
//! framework's own code and its request-built clause rather than inventing a second dialect
//! for a parameter whose EC2 words are not known.
//!
//! ## Where the words come from
//!
//! The fixed text of each sentence is EC2's, the words a sentence OFFERS included: AWS does not
//! offer them in the order the model declares them in, so they are written out as EC2 words
//! them and held to the member's own generated catalog by this module's own test — a catalog
//! that gains or loses a word fails there rather than leaving a sentence that offers one the
//! service does not accept. Everything else variable comes from the request: the value the
//! caller sent, bounded by the one echo every refusal of this crate quotes a request value
//! through ([`super::echoed_resource_id`]).

use crate::ops::describe_account_vpc_encryption_control::account_configuration::
    EXCLUDABLE_RESOURCES;
use crate::ops::types::{
    ACCELERATOR_MANUFACTURER_VALUES, ACCELERATOR_NAME_VALUES, ACCELERATOR_TYPE_VALUES,
    AFFINITY_VALUES, AGGREGATION_STATUS_ENUM_VALUES, ARCHITECTURE_TYPE_VALUES,
    ARCHITECTURE_VALUES_VALUES,
    AUTO_ACCEPT_SHARED_ASSOCIATIONS_VALUE_VALUES, AUTO_ACCEPT_SHARED_ATTACHMENTS_VALUE_VALUES,
    BARE_METAL_VALUES, BURSTABLE_PERFORMANCE_VALUES, CAPACITY_UNIT_VALUES,
    COPY_TAGS_FROM_SOURCE_VALUES, CPU_MANUFACTURER_VALUES,
    DEFAULT_HTTP_TOKENS_ENFORCED_STATE_VALUES, DEFAULT_INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
    DEFAULT_INSTANCE_METADATA_TAGS_STATE_VALUES, DEFAULT_ROUTE_TABLE_ASSOCIATION_VALUE_VALUES,
    DEFAULT_ROUTE_TABLE_PROPAGATION_VALUE_VALUES, DNS_RECORD_IP_TYPE_VALUES, DNS_SUPPORT_VALUE_VALUES,
    ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES, EVENT_TYPE_VALUES, FILTER_BY_DIMENSION_VALUES,
    FLEET_EVENT_TYPE_VALUES, FLEET_TYPE_VALUES, HOST_TENANCY_VALUES, HTTP_TOKENS_STATE_VALUES,
    IGMPV2_SUPPORT_VALUE_VALUES, INSTANCE_AUTO_RECOVERY_STATE_VALUES, INSTANCE_GENERATION_VALUES,
    INSTANCE_METADATA_ENDPOINT_STATE_VALUES, INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
    INSTANCE_METADATA_TAGS_STATE_VALUES, IP_ADDRESS_TYPE_VALUES, IP_SCOPE_ENUM_VALUES,
    IP_VERSION_ENUM_VALUES, LOCAL_STORAGE_TYPE_VALUES, LOCAL_STORAGE_VALUES, LOCK_MODE_VALUES,
    METADATA_DEFAULT_HTTP_TOKENS_STATE_VALUES, MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES,
    MULTICAST_SUPPORT_VALUE_VALUES, NETWORK_PROTOCOL_ENUM_VALUES, PERMISSION_GROUP_VALUES,
    PLACEMENT_STRATEGY_VALUES, PROTOCOL_VALUES, REPORT_STATUS_TYPE_VALUES,
    RESERVED_CAPACITY_ALLOCATION_STRATEGY_VALUES,
    RULE_ACTION_VALUES, SECONDARY_NETWORK_TYPE_VALUES,
    SECURITY_GROUP_REFERENCING_SUPPORT_VALUE_VALUES, SPREAD_LEVEL_VALUES,
    STATIC_SOURCES_SUPPORT_VALUE_VALUES, TARGET_CAPACITY_UNIT_TYPE_VALUES, TENANCY_VALUES,
    VIRTUALIZATION_TYPE_VALUES, VOLUME_TYPE_VALUES, VPC_ENDPOINT_TYPE_VALUES,
    VPN_ECMP_SUPPORT_VALUE_VALUES,
};
use crate::scaffolded::Scaffolded;

use super::{
    COPY_TAGS_FROM_SOURCE_VOLUME, FLEET_TYPE_INSTANT, FLEET_TYPE_MAINTAIN, FLEET_TYPE_REQUEST,
    INVALID_PARAMETER, INVALID_PARAMETER_VALUE, INVALID_REQUEST, SECONDARY_NETWORK_TYPE_RDMA,
    echoed_resource_id, invalid_parameter_value, is_modelled_catalog,
    parameter_enum_value_set_message, parameter_path, unpublished_word_message,
};

/// The member an IMDS token requirement is named by, on every shape that carries one
/// (`ModifyInstanceMetadataOptionsRequest$HttpTokens`,
/// `InstanceMetadataOptionsRequest$HttpTokens`, and the launch template's own).
pub const HTTP_TOKENS_MEMBER: &str = "HttpTokens";

/// The member the HTTP metadata endpoint's state is named by (`$HttpEndpoint`).
pub const HTTP_ENDPOINT_MEMBER: &str = "HttpEndpoint";

/// The member the IPv6 endpoint's state is named by (`$HttpProtocolIpv6`).
pub const HTTP_PROTOCOL_IPV6_MEMBER: &str = "HttpProtocolIpv6";

/// The member access to an instance's tags from its metadata is named by
/// (`$InstanceMetadataTags`).
pub const INSTANCE_METADATA_TAGS_MEMBER: &str = "InstanceMetadataTags";

/// The member the affinity between an instance and the Dedicated Host it runs on is named by
/// (`ModifyInstancePlacementRequest$Affinity`).
pub const AFFINITY_MEMBER: &str = "Affinity";

/// The member an instance's automatic recovery behaviour is named by
/// (`InstanceMaintenanceOptionsRequest$AutoRecovery` and the modify's own).
pub const AUTO_RECOVERY_MEMBER: &str = "AutoRecovery";

/// The member the health a caller REPORTS about an instance is named by
/// (`ReportInstanceStatusRequest$Status`): "the status of all instances listed", one of the
/// two words `ReportStatusType` publishes.
pub const REPORT_STATUS_MEMBER: &str = "Status";

/// The member the tenancy of the hardware a resource runs on is named by
/// (`Placement$Tenancy`, `ModifyInstancePlacementRequest$Tenancy`).
pub const TENANCY_MEMBER: &str = "Tenancy";

/// The member a placement group's strategy is named by
/// (`CreatePlacementGroupRequest$Strategy`).
pub const PLACEMENT_STRATEGY_MEMBER: &str = "Strategy";

/// The member the level a spread placement group spreads over is named by
/// (`CreatePlacementGroupRequest$SpreadLevel`).
pub const SPREAD_LEVEL_MEMBER: &str = "SpreadLevel";

/// The member an EBS volume's type is named by (`CreateVolumeRequest$VolumeType`,
/// `ModifyVolumeRequest$VolumeType`).
pub const VOLUME_TYPE_MEMBER: &str = "VolumeType";

/// EC2's error code for a tenancy the service cannot place a resource with — the code its
/// clients branch on for that condition, rather than a generic parameter code.
pub const INVALID_TENANCY: &str = "InvalidTenancy";

/// Refuse a request whose placement needs a tenancy the instance does not have, the way EC2
/// does: HTTP 400 [`INVALID_TENANCY`] with the sentence the operation words for the condition.
///
/// The one constructor for that code, so a tenancy refusal this crate answers from a handler
/// carries the same code the request boundary answers for a tenancy it cannot read. It is the
/// code for a tenancy that CONFLICTS with the resource it was asked for — a value the member
/// publishes which the placement cannot be made with — and not for a word the member does not
/// publish at all, which is a parameter whose VALUE the service cannot read
/// ([`member_catalog_refusal`] words that one).
pub fn invalid_tenancy<E>(message: impl Into<String>) -> Scaffolded<E> {
    Scaffolded::service_error(INVALID_TENANCY, 400, message)
}

/// The member the ARCHITECTURE of an image or of an imported instance is named by
/// (`RegisterImageRequest$Architecture`, `ImportInstanceLaunchSpecification$Architecture`).
pub const ARCHITECTURE_MEMBER: &str = "Architecture";

/// EC2's error code for an affinity between an instance and a Dedicated Host that the service
/// cannot place it with.
///
/// Each of the two members of a placement EC2 reads a WORD for carries a code of its own,
/// formed on the member it belongs to, rather than a generic parameter code.
pub const INVALID_AFFINITY: &str = "InvalidAffinity";

/// EC2's error code for a volume type it publishes no volumes of.
pub const UNKNOWN_VOLUME_TYPE: &str = "UnknownVolumeType";

/// The one fixed sentence EC2 words a placement group's strategy specification being
/// unreadable with: it states neither the value the request sent nor the strategies EC2
/// offers, so nothing of the request is echoed into it.
pub const PLACEMENT_STRATEGY_REFUSAL_MESSAGE: &str = "The placement strategy is invalid.";

/// The option members of the instance metadata service, each with the catalog it publishes and
/// the words EC2's own sentence OFFERS for it: the members whose value EC2 refuses in ONE
/// wording ([`metadata_option_refusal_message`]).
///
/// The offered words are part of EC2's fixed text rather than a rendering of the catalog — AWS
/// offers a state's words with the enabling one first, which is neither the order the model
/// declares them in nor the order codegen sorts them in — so they are written out, and held to
/// the member's own catalog by this module's own test rather than by the sentence being built
/// from it.
///
/// The three endpoint-state catalogs publish the same two words, so the member is what tells
/// them apart; the catalogs the ACCOUNT-wide defaults publish are wider (they carry a word for
/// "no preference" these per-instance members do not), so a default's own refusal is not this
/// one and is not worded here.
const METADATA_OPTION_MEMBERS: [(&str, &[&str], &str); 4] = [
    (
        HTTP_TOKENS_MEMBER,
        HTTP_TOKENS_STATE_VALUES,
        "'optional' or 'required'",
    ),
    (
        HTTP_ENDPOINT_MEMBER,
        INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
        "'enabled' or 'disabled'",
    ),
    (
        HTTP_PROTOCOL_IPV6_MEMBER,
        INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
        "'enabled' or 'disabled'",
    ),
    (
        INSTANCE_METADATA_TAGS_MEMBER,
        INSTANCE_METADATA_TAGS_STATE_VALUES,
        "'enabled' or 'disabled'",
    ),
];

/// How EC2 states a metadata option outside the catalog its member publishes: `A value of
/// '<value>' is not valid for <Member>. Specify either '<word>' or '<word>' and try again.`
///
/// The one wording for the whole option set, which is how the operation that modifies them
/// words the refusal of its hop limit too — the same sentence with the member's published RANGE
/// where this one offers its words (`crate::ops::modify_instance_metadata_options`). `offered`
/// is the words EC2 offers for that member ([`METADATA_OPTION_MEMBERS`]), and the value is the
/// caller's own, bounded by the one echo every refusal of this crate quotes a request value
/// through.
pub fn metadata_option_refusal_message(member: &str, offered: &str, value: &str) -> String {
    format!(
        "A value of '{value}' is not valid for {member}. Specify either {offered} and try again.",
        value = echoed_resource_id(value),
    )
}

/// The words EC2's sentence offers for an auto recovery outside its catalog, as that sentence
/// quotes them. Fixed text, like every other offered word list here, and held to the member's
/// own catalog by this module's own test.
const AUTO_RECOVERY_OFFERED_WORDS: &str = "\"default\" or \"disabled\"";

/// How EC2 states an `AutoRecovery` outside the catalog the member publishes: `"<value>" is
/// an invalid option for auto recovery. Specify "default" or "disabled" and try again.`
///
/// EC2 names the SETTING in words here rather than the member, and quotes with double quotes
/// rather than single ones, so the sentence is its own rather than a rendering of a shared
/// template.
pub fn auto_recovery_refusal_message(value: &str) -> String {
    format!(
        "\"{value}\" is an invalid option for auto recovery. Specify \
         {AUTO_RECOVERY_OFFERED_WORDS} and try again.",
        value = echoed_resource_id(value),
    )
}

/// How EC2's parameter layer states a value it cannot read for one member: `Invalid value
/// '<value>' for <Member>.`
///
/// The sentence states no value set at all — which words a surface accepts differs between the
/// members that carry one — so only the value the request sent is interpolated, and the member
/// is named as the API spells it. This is the wording the members of a placement are refused
/// with: the tenancy of the hardware an instance runs on, and its affinity with the host it
/// runs on.
pub fn invalid_value_for_member_message(member: &str, value: &str) -> String {
    format!(
        "Invalid value '{value}' for {member}.",
        value = echoed_resource_id(value),
    )
}

/// How EC2 states a volume type it publishes no volumes of: `Unsupported volume type
/// '<type>' for volume creation.`
///
/// One sentence for the class wherever a volume type is read — the create, the copy and the
/// modify of a volume's type — which is how EC2 words it on each of them.
pub fn unknown_volume_type_message(value: &str) -> String {
    format!(
        "Unsupported volume type '{value}' for volume creation.",
        value = echoed_resource_id(value),
    )
}

/// The suffix the members that say whether a resource type's traffic is EXCLUDED from
/// encryption enforcement carry on the per-VPC modify
/// (`smithy_query(query="shape",shape="ModifyVpcEncryptionControlRequest")` — every one of them
/// is `<Resource>Exclusion`), which is what names that parameter class beside the catalog they
/// publish: other members of this model publish the same two words.
pub const EXCLUSION_MEMBER_SUFFIX: &str = "Exclusion";

/// The words EC2's sentence OFFERS for an exclusion state, as that sentence lists them: the
/// ENABLING word first.
///
/// Fixed text, like the other offered word lists here ([`METADATA_OPTION_MEMBERS`] records the
/// rule): AWS offers a state's words with the enabling one first, which is the order the model
/// declares them in (`smithy_query(query="shape",
/// shape="VpcEncryptionControlExclusionStateInput")` reports `enable` then `disable`) and not
/// the order codegen sorts the generated catalog into — so they are written out here and held to
/// the member's own catalog by this module's own test rather than rendered from it.
pub const EXCLUSION_STATE_OFFERED_WORDS: &str = "enable, disable";

/// How EC2 states an exclusion outside the catalog a PER-VPC configuration's members publish:
/// the fixed sentence `Exclusions must be one of: [<words>]`.
///
/// RECORDED, for both surfaces that carry those members — the configuration a VPC create takes
/// and `ModifyVpcEncryptionControl` — and NOT per member: the members that say whether one
/// resource type's traffic is excluded from encryption enforcement publish the catalog
/// `VpcEncryptionControlExclusionStateInput` holds, and EC2 states the rule for that parameter
/// CLASS, so the sentence names neither the member that broke the rule nor the value it
/// carried. That is also how the `Mode` beside them is refused
/// ([`crate::ops::create_vpc_encryption_control::vpc_encryption_controls::vpc_encryption_control_mode_refusal_message`]),
/// the other enumerated parameter of this surface. The words are the ones EC2 offers, in its
/// own order ([`EXCLUSION_STATE_OFFERED_WORDS`]).
///
/// The ONE definition of the sentence, read by the boundary's walk
/// ([`member_catalog_refusal`], keyed on [`EXCLUSION_MEMBER_SUFFIX`] and the catalog) and by
/// the handlers that resolve such a member themselves, so one class cannot be refused in two
/// wordings. The ACCOUNT-wide members are a different parameter and carry the per-member
/// sentence below.
pub fn exclusions_refusal_message() -> String {
    format!("Exclusions must be one of: [{EXCLUSION_STATE_OFFERED_WORDS}]")
}

/// How EC2 states an exclusion outside the catalog an ACCOUNT-WIDE member publishes: `Value
/// (<value>) for parameter <member> is invalid. Must be one of: <words>`.
///
/// RECORDED for that surface. The account-wide configuration names each resource type with a
/// member of its own (`ModifyAccountVpcEncryptionControlRequest`), and that refusal names the
/// parameter, the value the request sent and the words the member takes — unlike the per-VPC
/// sentence above, which states the class. `member` is the member as the REQUEST spells it, so
/// each operation's own spelling is named rather than one taken for the other.
pub fn exclusion_state_refusal_message(member: &str, value: &str) -> String {
    format!(
        "Value ({value}) for parameter {member} is invalid. Must be one of: \
         {EXCLUSION_STATE_OFFERED_WORDS}",
        value = echoed_resource_id(value),
    )
}

/// The members of the APPLICATION STATUS CHECK surface that take a word from a catalog, each
/// with the catalog it publishes and the words EC2's own sentence OFFERS for it: the members
/// that surface refuses a value for in ONE wording
/// ([`application_status_check_refusal_message`]).
///
/// The offered words are part of EC2's fixed text rather than a rendering of the catalog — the
/// sentence offers them in the order the MODEL declares them
/// (`smithy_query(query="shape",shape="AggregationStatusEnum")` reports `included` then
/// `excluded`), which is not the order codegen sorts the generated catalog into — so they are
/// written out here and held to the member's own catalog by this module's own test rather than
/// rendered from it.
const APPLICATION_STATUS_CHECK_MEMBERS: [(&str, &[&str], &str); 4] = [
    (
        "Aggregation",
        AGGREGATION_STATUS_ENUM_VALUES,
        "included, excluded",
    ),
    ("Protocol", NETWORK_PROTOCOL_ENUM_VALUES, "http, https"),
    ("IpVersion", IP_VERSION_ENUM_VALUES, "ipv4, ipv6"),
    ("IpScope", IP_SCOPE_ENUM_VALUES, "private"),
];

/// How the application status check surface states a value outside the catalog one of its
/// members publishes: `Invalid value '<value>' for parameter <Member>. Allowed values:
/// [<words>].`
///
/// One wording for every word-valued member of that surface, with the member named as the API
/// spells it, the words EC2 offers for it ([`APPLICATION_STATUS_CHECK_MEMBERS`]) and the value
/// the caller sent, bounded by the one echo every refusal of this crate quotes a request value
/// through.
pub fn application_status_check_refusal_message(
    member: &str,
    offered: &str,
    value: &str,
) -> String {
    format!(
        "Invalid value '{value}' for parameter {member}. Allowed values: [{offered}].",
        value = echoed_resource_id(value),
    )
}

/// The member the UNIT a supportability score's capacity is asked in is named by
/// (`GetCapacityManagerSupportabilityScoresRequest$CapacityUnit`).
pub const CAPACITY_UNIT_MEMBER: &str = "CapacityUnit";

/// The words EC2's sentence offers for a capacity unit, as that sentence lists them: the order
/// the model declares the `CapacityUnit` catalog in
/// (`smithy_query(query="shape",shape="CapacityUnit")` reports `vcpus` then `instances`), which
/// is not the order codegen sorts the generated catalog into. Fixed text, held to the member's
/// own catalog by this module's own test.
pub const CAPACITY_UNIT_OFFERED_WORDS: &str = "vcpus, instances";

/// How EC2 states a `CapacityUnit` outside the catalog the member publishes: `The value
/// '<value>' for CapacityUnit isn't valid. Valid values: vcpus, instances.`
pub fn capacity_unit_refusal_message(value: &str) -> String {
    format!(
        "The value '{value}' for {CAPACITY_UNIT_MEMBER} isn't valid. Valid values: \
         {CAPACITY_UNIT_OFFERED_WORDS}.",
        value = echoed_resource_id(value),
    )
}

/// The member a capacity-manager report is NARROWED by one dimension of
/// (`DimensionCondition$Dimension`), which is what names that parameter beside the catalog it
/// publishes: the member that GROUPS a report publishes the same value set
/// ([`crate::ops::types::GROUP_BY_VALUES`]) and is refused as its own parameter.
pub const FILTER_BY_DIMENSION_MEMBER: &str = "Dimension";

/// How EC2 states a `FilterBy` dimension outside the catalog the member publishes: `The
/// FilterBy dimension(s) '<value>' aren't valid.`
///
/// The sentence names the REQUEST member the condition arrived under rather than the dimension
/// member itself, and states no value set at all, so only the value the caller sent is
/// interpolated — bounded by the one echo every refusal of this crate quotes a request value
/// through.
pub fn filter_by_dimension_refusal_message(value: &str) -> String {
    format!(
        "The FilterBy dimension(s) '{value}' aren't valid.",
        value = echoed_resource_id(value),
    )
}

/// The member the TYPE of a secondary network is named by
/// (`CreateSecondaryNetworkRequest$NetworkType`).
pub const SECONDARY_NETWORK_TYPE_MEMBER: &str = "NetworkType";

/// The secondary network types EC2 OFFERS a caller in the sentence below, in the order it
/// offers them.
///
/// RECORDED: the refusal AWS answers for a type it cannot read offers `rdma` alone — not the
/// whole modelled catalog ([`crate::ops::types::SECONDARY_NETWORK_TYPE_VALUES`], which also
/// publishes the virtual-edge type this emulator serves) — so the set is stated the way the
/// service states it, and each entry names a catalog member so a regenerated catalog that
/// renamed one fails this module's own test rather than offering a spelling the service does
/// not accept.
pub const SECONDARY_NETWORK_TYPES_OFFERED: &[&str] = &[SECONDARY_NETWORK_TYPE_RDMA];

/// How EC2 states a secondary network type it cannot read: `Invalid secondary network type
/// <value>. The secondary network type must be one of the following: [rdma]`.
///
/// The value the request sent is named UNQUOTED, as that sentence writes it, and echoed through
/// the one echo every refusal of this crate quotes a caller-chosen value through.
pub fn secondary_network_type_refusal_message(value: &str) -> String {
    format!(
        "Invalid secondary network type {}. The secondary network type must be one of the \
         following: [{}]",
        echoed_resource_id(value),
        SECONDARY_NETWORK_TYPES_OFFERED.join(", "),
    )
}

/// The member the SOURCE a multi-volume snapshot copies its tags from is named by
/// (`CreateSnapshotsRequest$CopyTagsFromSource`).
pub const COPY_TAGS_FROM_SOURCE_MEMBER: &str = "CopyTagsFromSource";

/// How EC2 states a `CopyTagsFromSource` outside the catalog the member publishes:
/// `CopyTagsFromSource parameter must be volume.`
///
/// The catalog holds ONE word (`smithy_query(query="shape",shape="CopyTagsFromSource")`), and
/// the sentence states that word rather than a value set; nothing of the request is echoed into
/// it.
pub fn copy_tags_from_source_refusal_message() -> String {
    format!("{COPY_TAGS_FROM_SOURCE_MEMBER} parameter must be {COPY_TAGS_FROM_SOURCE_VOLUME}.")
}

/// The member the DNS records an endpoint's addresses are published as is named by
/// (`DnsOptionsSpecification$DnsRecordIpType`).
pub const DNS_RECORD_IP_TYPE_MEMBER: &str = "DnsRecordIpType";

/// EC2's own error code for a DNS record IP type it cannot read, the code a client branches on
/// for that refusal rather than a generic model-constraint one.
pub const INVALID_DNS_RECORD_IP_TYPE: &str = "InvalidDnsRecordIpType";

/// The record types EC2 OFFERS a caller in the sentence below, in the order it offers them —
/// neither the order codegen sorts the generated catalog into
/// ([`crate::ops::types::DNS_RECORD_IP_TYPE_VALUES`]) nor the order the model declares it in.
/// Fixed text, held to the member's own catalog by this module's own test.
pub const DNS_RECORD_IP_TYPES_OFFERED: &str = "ipv4, ipv6, dualstack, service-defined";

/// How EC2 states a `DnsRecordIpType` it cannot read: HTTP 400 [`INVALID_DNS_RECORD_IP_TYPE`]
/// with the value the request sent and the record types it accepts — `Unrecognized VPC Endpoint
/// Dns Record IP Type <value>, expected one of [ipv4, ipv6, dualstack, service-defined]`.
///
/// The sibling of the sentence EC2 words an unreadable endpoint TYPE with
/// ([`super::unrecognized_vpc_endpoint_type_message`]): the same surface, the same shape of
/// sentence, each under the code EC2 publishes for its own member.
pub fn unrecognized_dns_record_ip_type_message(value: &str) -> String {
    format!(
        "Unrecognized VPC Endpoint Dns Record IP Type {}, expected one of \
         [{DNS_RECORD_IP_TYPES_OFFERED}]",
        echoed_resource_id(value),
    )
}

/// The member the PROTOCOL a Reachability Analyzer path is analyzed for is named by
/// (`CreateNetworkInsightsPathRequest$Protocol`), as the API spells it.
pub const NETWORK_INSIGHTS_PROTOCOL_MEMBER: &str = "Protocol";

/// The member the TYPE of the events a fleet's history is narrowed to is named by
/// (`DescribeFleetHistoryRequest$EventType` and the Spot Fleet history's own `$EventType`).
pub const EVENT_TYPE_MEMBER: &str = "EventType";

/// How EC2 states an `EventType` outside the catalog its member publishes: `The EventType
/// <value> is invalid.`
///
/// The sentence names the member as the API spells it and the value the request sent — bounded
/// by the one echo every refusal of this crate quotes a request value through — and states no
/// value set at all, so the two history surfaces that carry this member are refused in it
/// whichever catalog of event types theirs publishes.
pub fn event_type_refusal_message(value: &str) -> String {
    format!(
        "The {EVENT_TYPE_MEMBER} {value} is invalid.",
        value = echoed_resource_id(value),
    )
}

/// The member the MODE a snapshot is locked in is named by (`LockSnapshotRequest$LockMode`).
pub const LOCK_MODE_MEMBER: &str = "LockMode";

/// The lock modes AWS's own validation clause states for that member, in the order it states
/// them: the governance mode first.
///
/// Fixed text, like every other offered word list here ([`METADATA_OPTION_MEMBERS`] records the
/// rule): the order is neither the one the model declares nor the one codegen sorts the
/// generated catalog into, so the words are written out and held to the member's own catalog by
/// this module's own test.
pub const LOCK_MODE_OFFERED_WORDS: &str = "governance, compliance";

/// How EC2 states a `LockMode` outside the catalog the member publishes: AWS's own validation
/// clause for a value outside a published value set
/// ([`super::parameter_enum_value_set_message`]), naming the member as the REQUEST spells it and
/// the modes it takes.
pub fn lock_mode_refusal_message(value: &str) -> String {
    parameter_enum_value_set_message(
        &parameter_path(LOCK_MODE_MEMBER),
        value,
        LOCK_MODE_OFFERED_WORDS,
    )
}

/// The member the disk image format of a VM EXPORT is named by
/// (`ExportImageRequest$DiskImageFormat`, and `ExportToS3TaskSpecification$DiskImageFormat` for
/// an instance's export): both are VM Import/Export's own surface, which refuses a format it
/// cannot read as a malformed parameter.
pub const DISK_IMAGE_FORMAT_MEMBER: &str = "DiskImageFormat";

/// The member whether a zone group is opted in to is named by
/// (`ModifyAvailabilityZoneGroupRequest$OptInStatus`).
pub const OPT_IN_STATUS_MEMBER: &str = "OptInStatus";

/// EC2's own error code for an opt-in status it cannot read — the code its clients branch on for
/// that condition, rather than a generic parameter code.
pub const INVALID_OPT_IN_STATUS: &str = "InvalidOptInStatus";

/// The opt-in statuses EC2 OFFERS in the sentence below, separated as that sentence separates
/// them (`/`) and in the order it offers them: the opting-IN word first.
///
/// Fixed text, held to the member's own catalog by this module's own test, for the reason
/// [`LOCK_MODE_OFFERED_WORDS`] records.
pub const OPT_IN_STATUS_OFFERED_WORDS: &str = "opted-in/not-opted-in";

/// How EC2 states an `OptInStatus` outside the catalog the member publishes: `Invalid opt-in
/// status provided, valid options are opted-in/not-opted-in.`
///
/// Fixed text end to end — the sentence names the setting in words rather than the member, and
/// echoes no part of the request at all.
pub fn opt_in_status_refusal_message() -> String {
    format!("Invalid opt-in status provided, valid options are {OPT_IN_STATUS_OFFERED_WORDS}.")
}

/// The member the GROUP a permission is granted to or taken from is named by
/// (`CreateVolumePermission$Group`, `LaunchPermission$Group`, `LoadPermissionRequest$Group`).
pub const PERMISSION_GROUP_MEMBER: &str = "Group";

/// The parameter EC2 names a grantee group back by in the sentence below: the name the WIRE
/// spells the flat list of them under, which every operation that takes one carries
/// (`ModifySnapshotAttributeRequest$GroupNames` and the AMI and FPGA image attribute modifies
/// each declare it with the xml name `UserGroup`).
pub const USER_GROUP_PARAMETER: &str = "UserGroup";

/// EC2's own error code for an item of an attribute whose value the service cannot use.
pub const INVALID_AMI_ATTRIBUTE_ITEM_VALUE: &str = "InvalidAMIAttributeItemValue";

/// The item type an AMI launch permission's ACCOUNT grantee is named by in the sentence below —
/// the member the model declares for it, as EC2 spells it in a message
/// (`LaunchPermission$UserId`).
pub const USER_ID_ITEM_TYPE: &str = "userId";

/// How EC2 states an item of an AMI attribute whose value it cannot use: `Invalid attribute item
/// value "<value> " for <item type> item type.`
///
/// Fixed text apart from the value the REQUEST submitted and the item type of the list that
/// carried it; EC2 echoes the value with a trailing space inside the quotes, which is part of the
/// sentence rather than of the value, so the echo itself is the request's bytes bounded by the one
/// echo every refusal of this crate quotes a caller-chosen value through
/// ([`echoed_resource_id`]).
///
/// The ONE wording of that class for the AMI attribute surface, keyed by item type, so no two
/// grantee lists of one attribute can word the same violation differently.
pub fn ami_attribute_item_value_refusal_message(item_type: &str, value: &str) -> String {
    format!(
        "Invalid attribute item value \"{value} \" for {item_type} item type.",
        value = echoed_resource_id(value),
    )
}

/// Refuse an item of an AMI attribute whose value EC2 cannot use: HTTP 400
/// [`INVALID_AMI_ATTRIBUTE_ITEM_VALUE`] with [`ami_attribute_item_value_refusal_message`].
pub fn invalid_ami_attribute_item_value<E>(item_type: &str, value: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
        400,
        ami_attribute_item_value_refusal_message(item_type, value),
    )
}

/// How EC2 states a permission group outside the catalog the member publishes: `UserGroup
/// <value>`.
///
/// Terse: the parameter as the wire spells the list of groups and the value the request sent,
/// bounded by the one echo every refusal of this crate quotes a request value through. Neither
/// the value set nor a reason is stated, so nothing of the model is written into it.
pub fn permission_group_refusal_message(value: &str) -> String {
    format!(
        "{USER_GROUP_PARAMETER} {value}",
        value = echoed_resource_id(value),
    )
}

/// The member encryption support for a transit gateway is named by
/// (`ModifyTransitGatewayOptions$EncryptionSupport` and the create's own options).
pub const ENCRYPTION_SUPPORT_MEMBER: &str = "EncryptionSupport";

/// The segment the constraint walk paths a LIST ELEMENT by, after the element's 1-based
/// position (`aws_smithy_schema_server::constraints::path` spells an element
/// `<list>.<position>.member`).
const WALKED_LIST_ELEMENT_SEGMENT: &str = "member";

/// The member a catalog violation names, as the API spells it, with a list ELEMENT's position
/// taken out: `cpuManufacturers.1.member` is `CpuManufacturers`.
///
/// The walk paths an element of a list through its position and a fixed element segment
/// ([`WALKED_LIST_ELEMENT_SEGMENT`]), neither of which names a member at all, so the LIST is the
/// parameter a caller has to fix for a word one of its entries got wrong — which is how EC2 names
/// it. Everything else is the path's last segment, as the member the model declares
/// ([`super::parameter_member_name`]).
pub fn catalog_member_name(path: &str) -> String {
    let named = path
        .rsplit('.')
        .find(|segment| {
            !segment.is_empty()
                && *segment != WALKED_LIST_ELEMENT_SEGMENT
                && !segment.bytes().all(|byte| byte.is_ascii_digit())
        })
        .unwrap_or(path);
    super::parameter_member_name(named)
}

/// The member the strategy a fleet fills RESERVED capacity in is named by
/// (`ReservedCapacityOptionsRequest$AllocationStrategy`).
///
/// The Spot and the On-Demand options of the same request name their own strategies by this
/// member too, each publishing a catalog of its own, so the pair is what names this parameter —
/// the way every refusal here is keyed.
pub const RESERVED_CAPACITY_ALLOCATION_STRATEGY_MEMBER: &str = "AllocationStrategy";

/// How EC2 states a reserved-capacity `AllocationStrategy` outside the catalog the member
/// publishes: `AllocationStrategy must be "<word>"`.
///
/// The sentence states the member's ONE legal value in double quotes rather than a value set —
/// "The only supported value is `prioritized`"
/// (`ReservedCapacityOptionsRequest$AllocationStrategy`) — and echoes no part of the request at
/// all. `catalog` is the member's own value set, which holds exactly that one word (this
/// module's own test pins it), so the word comes from the model rather than from text written
/// here.
pub fn reserved_capacity_allocation_strategy_refusal_message(catalog: &[&str]) -> String {
    format!(
        "{RESERVED_CAPACITY_ALLOCATION_STRATEGY_MEMBER} must be \"{word}\"",
        word = catalog.first().copied().unwrap_or_default(),
    )
}

/// The member the UNIT a fleet's target capacity is measured in is named by
/// (`TargetCapacitySpecificationRequest$TargetCapacityUnitType`, and the spot placement score
/// read's own member).
pub const TARGET_CAPACITY_UNIT_TYPE_MEMBER: &str = "TargetCapacityUnitType";

/// The member the PROTOCOLS a packet header statement matches are named by
/// (`PacketHeaderStatementRequest$Protocols`): the LIST form of the single protocol a
/// Reachability Analyzer path is analyzed for ([`NETWORK_INSIGHTS_PROTOCOL_MEMBER`]), publishing
/// the same catalog and refused in the same sentence — which names the protocol in the SINGULAR,
/// because what it reports is the one entry the service could not read.
pub const PACKET_HEADER_PROTOCOLS_MEMBER: &str = "Protocols";

/// The member a FLEET's type is named by (`CreateFleetRequest$Type`, and the Spot Fleet
/// configuration's own `SpotFleetRequestConfigData$Type`, which publishes the same catalog).
pub const FLEET_TYPE_MEMBER: &str = "Type";

/// The SHAPE EC2 names that member by in the sentence below. The refusal names the enum rather
/// than the member the request spells: `FleetType must be …`.
const FLEET_TYPE_SHAPE: &str = "FleetType";

/// The fleet types EC2 OFFERS in the sentence below, in the order it offers them, each naming
/// the catalog member it offers — so a regenerated catalog that renamed one fails to compile
/// here rather than offering a spelling the service does not accept.
///
/// Fixed text, like every other offered word list here: that order is neither the one the model
/// declares (`smithy_query(query="shape",shape="FleetType")` reports instant, maintain then
/// request) nor the one codegen sorts the generated catalog into, so the words are written out
/// and held to the member's own catalog by this module's own test.
const FLEET_TYPES_OFFERED: [&str; 3] =
    [FLEET_TYPE_REQUEST, FLEET_TYPE_MAINTAIN, FLEET_TYPE_INSTANT];

/// How EC2 states a fleet `Type` outside the catalog the member publishes: `FleetType must be
/// "request", "maintain" or "instant"`.
///
/// Fixed text end to end — it states the types the fleet may be of and echoes no part of the
/// request at all, which is how AWS words this refusal.
pub fn fleet_type_refusal_message() -> String {
    let [first, second, last] = FLEET_TYPES_OFFERED;
    format!("{FLEET_TYPE_SHAPE} must be \"{first}\", \"{second}\" or \"{last}\"")
}

/// Whether the value `catalog` names outside the catalog `member` publishes is one EC2 reads
/// BEFORE it answers a `DryRun` probe.
///
/// "If you have the required permissions, the error response is `DryRunOperation`" is the answer
/// to a request EC2 would otherwise have carried out, so a probe carrying a value the service
/// itself holds to a catalog is answered THAT member's refusal rather than the verdict. WHICH of
/// a request's values are read that early is a fact of the MEMBER rather than of the operation
/// carrying it — the recorded traffic has one `CreateFleet` answering a probe the fleet type's
/// own refusal and another answering the verdict for a value outside the catalog its reserved
/// capacity options publish — so the members are recorded here, keyed on the member together
/// with its value set the way every refusal of this module is.
///
/// Every other catalog this model declares is a rule the model alone imposes: a probe carrying a
/// value outside one is answered the verdict, and the same request without the flag is refused
/// for the value exactly as before (`crate::service::dry_run`).
///
/// What is recorded: the members of the ACCOUNT-WIDE instance metadata defaults
/// ([`METADATA_DEFAULT_MEMBERS`]), the type a FLEET is of ([`FLEET_TYPE_MEMBER`]), the TENANCY
/// of the hardware a resource is placed on ([`TENANCY_MEMBER`]) and the type a VPC ENDPOINT is
/// created as — the parameters whose own refusal a recorded probe was answered with. The
/// endpoint type is keyed on its value set alone, the way the refusal of it is
/// ([`super::is_vpc_endpoint_type_catalog`]).
///
/// The word-valued members of an INSTANCE REQUIREMENTS specification are NOT among them: the
/// recorded traffic has a probe carrying a value outside one of those catalogs answered the
/// verdict, so that specification is read with everything else the call would have stored.
pub fn catalog_read_ahead_of_the_dry_run_probe(member: &str, catalog: &[&str]) -> bool {
    let in_family = |family: &[(&str, &[&str], &str)]| {
        family
            .iter()
            .any(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    };
    in_family(&METADATA_DEFAULT_MEMBERS)
        || (member == FLEET_TYPE_MEMBER && is_modelled_catalog(catalog, FLEET_TYPE_VALUES))
        || (member == TENANCY_MEMBER
            && [TENANCY_VALUES, HOST_TENANCY_VALUES]
                .iter()
                .any(|published| is_modelled_catalog(catalog, published)))
        || is_modelled_catalog(catalog, VPC_ENDPOINT_TYPE_VALUES)
}

/// The members of an INSTANCE REQUIREMENTS specification that take their words from a catalog,
/// each with the catalog it publishes and the words EC2's own sentence OFFERS for it: the members
/// refused in ONE wording across that specification
/// ([`instance_requirement_refusal_message`]).
///
/// The offered words are part of EC2's fixed text rather than a rendering of the catalog — the
/// sentence states them in the order the MODEL declares the member's enum
/// (`smithy_query(query="shape",shape="CpuManufacturer")` reports intel, amd,
/// amazon-web-services then apple, which is the order the recorded refusal of that member
/// states), and that is not the order codegen sorts the generated catalog into — so they are
/// written out here and held to the member's own catalog by this module's own test.
///
/// The ARCHITECTURE and the VIRTUALIZATION type a request asks the catalog about are members of
/// the REQUEST rather than of the requirements it carries
/// (`smithy_query(query="operation",operation="GetInstanceTypesFromInstanceRequirements")`) and
/// are refused in this same wording: the sentence belongs to the parameter class, which is why
/// nothing here keys on the operation that carried the value.
const INSTANCE_REQUIREMENT_MEMBERS: [(&str, &[&str], &str); 11] = [
    (
        "CpuManufacturers",
        CPU_MANUFACTURER_VALUES,
        "intel, amd, amazon-web-services, apple",
    ),
    (
        "AcceleratorManufacturers",
        ACCELERATOR_MANUFACTURER_VALUES,
        "amazon-web-services, amd, nvidia, xilinx, habana",
    ),
    (
        "AcceleratorTypes",
        ACCELERATOR_TYPE_VALUES,
        "gpu, fpga, inference, media",
    ),
    (
        "AcceleratorNames",
        ACCELERATOR_NAME_VALUES,
        "a100, inferentia, k520, k80, m60, radeon-pro-v520, t4, vu9p, v100, a10g, h100, t4g, \
         l40s, l4, gaudi-hl-205, inferentia2, trainium, trainium2, u30",
    ),
    ("BareMetal", BARE_METAL_VALUES, "included, required, excluded"),
    (
        "BurstablePerformance",
        BURSTABLE_PERFORMANCE_VALUES,
        "included, required, excluded",
    ),
    (
        "InstanceGenerations",
        INSTANCE_GENERATION_VALUES,
        "current, previous",
    ),
    (
        "LocalStorage",
        LOCAL_STORAGE_VALUES,
        "included, required, excluded",
    ),
    ("LocalStorageTypes", LOCAL_STORAGE_TYPE_VALUES, "hdd, ssd"),
    (
        "VirtualizationTypes",
        VIRTUALIZATION_TYPE_VALUES,
        "hvm, paravirtual",
    ),
    (
        "ArchitectureTypes",
        ARCHITECTURE_TYPE_VALUES,
        "i386, x86_64, arm64, x86_64_mac, arm64_mac",
    ),
];

/// How EC2 states a value outside the catalog one instance-requirement member publishes: `The
/// value '<value>' for <Member> is not valid. Valid values: [<words>]`.
///
/// One wording for every word-valued member of that specification, with the member named as the
/// API spells it, the words EC2 offers for it ([`INSTANCE_REQUIREMENT_MEMBERS`]) and the value
/// the caller sent, bounded by the one echo every refusal of this crate quotes a request value
/// through. A member carried as a LIST is named by the list, which is the parameter the caller
/// has to fix ([`catalog_member_name`]).
pub fn instance_requirement_refusal_message(member: &str, offered: &str, value: &str) -> String {
    format!(
        "The value '{value}' for {member} is not valid. Valid values: [{offered}]",
        value = echoed_resource_id(value),
    )
}

/// The member the address families an endpoint answers on is named by
/// (`CreateInstanceConnectEndpointRequest$IpAddressType`).
pub const IP_ADDRESS_TYPE_MEMBER: &str = "IpAddressType";

/// The address types EC2 OFFERS in the sentence below, in the order it offers them: the two
/// single-family words first and the dual-stack one last.
///
/// Fixed text, like every other offered word list here ([`METADATA_OPTION_MEMBERS`] records the
/// rule): that order is neither the one the model declares
/// (`smithy_query(query="shape",shape="IpAddressType")` reports ipv4, dualstack then ipv6) nor
/// the one codegen sorts the generated catalog into, so the words are written out and held to
/// the member's own catalog by this module's own test.
pub const IP_ADDRESS_TYPES_OFFERED: &str = "ipv4, ipv6, dualstack";

/// How EC2 states an `IpAddressType` outside the catalog the member publishes: `The value for
/// ipAddressType isn't valid. Valid values: ipv4, ipv6, dualstack`.
///
/// The sentence names the member as the WIRE spells it ([`parameter_path`]) and echoes no part
/// of the request at all: it states the rule rather than the value that broke it.
pub fn ip_address_type_refusal_message() -> String {
    format!(
        "The value for {member} isn't valid. Valid values: {IP_ADDRESS_TYPES_OFFERED}",
        member = parameter_path(IP_ADDRESS_TYPE_MEMBER),
    )
}

/// The member whether a token is enforced for the instance metadata service is named by on the
/// ACCOUNT-WIDE defaults (`ModifyInstanceMetadataDefaultsRequest$HttpTokensEnforced`).
pub const HTTP_TOKENS_ENFORCED_MEMBER: &str = "HttpTokensEnforced";

/// The option members of the ACCOUNT-WIDE instance metadata defaults, each with the catalog it
/// publishes and the words EC2's own sentence OFFERS for it: the members whose value that
/// surface refuses in ONE wording ([`metadata_default_refusal_message`]).
///
/// These catalogs are WIDER than the per-instance options' ([`METADATA_OPTION_MEMBERS`]) — each
/// carries a word for "no preference" the per-instance members do not — so an account default is
/// a different parameter from the per-instance option of the same name, keyed on the pair the way
/// every refusal here is, and refused in its own sentence.
///
/// The offered words are part of EC2's fixed text rather than a rendering of the catalog: AWS
/// offers a state's words with the enabling one first, which is neither the order the model
/// declares them in nor the order codegen sorts them into, so they are written out here and held
/// to the member's own catalog by this module's own test.
const METADATA_DEFAULT_MEMBERS: [(&str, &[&str], &str); 4] = [
    (
        HTTP_TOKENS_MEMBER,
        METADATA_DEFAULT_HTTP_TOKENS_STATE_VALUES,
        "\"optional\", \"required\", or \"no-preference\"",
    ),
    (
        HTTP_ENDPOINT_MEMBER,
        DEFAULT_INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
        "\"enabled\", \"disabled\", or \"no-preference\"",
    ),
    (
        INSTANCE_METADATA_TAGS_MEMBER,
        DEFAULT_INSTANCE_METADATA_TAGS_STATE_VALUES,
        "\"enabled\", \"disabled\", or \"no-preference\"",
    ),
    (
        HTTP_TOKENS_ENFORCED_MEMBER,
        DEFAULT_HTTP_TOKENS_ENFORCED_STATE_VALUES,
        "\"enabled\", \"disabled\", or \"no-preference\"",
    ),
];

/// How EC2 states an account-wide metadata default outside the catalog its member publishes:
/// `Invalid value for <Member>. Expected "<word>", "<word>", or "<word>".`
///
/// Fixed text apart from the member, which is named as the API spells it, and the words EC2
/// offers for it ([`METADATA_DEFAULT_MEMBERS`]): no part of the request is echoed into it.
pub fn metadata_default_refusal_message(member: &str, offered: &str) -> String {
    format!("Invalid value for {member}. Expected {offered}.")
}

/// The option members of a TRANSIT GATEWAY and of its multicast domains, each with the catalog it
/// publishes: the members whose value those surfaces refuse in ONE wording
/// ([`transit_gateway_option_refusal_message`]).
///
/// Each says whether one capability of the gateway is turned on, and each publishes a catalog of
/// its own holding the same two words (`smithy_query(query="shape",shape="DnsSupportValue")`), so
/// the member is what tells them apart — other members of this model publish those two words
/// too, which is why the pair is what keys the refusal here.
const TRANSIT_GATEWAY_OPTION_MEMBERS: [(&str, &[&str]); 10] = [
    (
        "AutoAcceptSharedAttachments",
        AUTO_ACCEPT_SHARED_ATTACHMENTS_VALUE_VALUES,
    ),
    (
        "DefaultRouteTableAssociation",
        DEFAULT_ROUTE_TABLE_ASSOCIATION_VALUE_VALUES,
    ),
    (
        "DefaultRouteTablePropagation",
        DEFAULT_ROUTE_TABLE_PROPAGATION_VALUE_VALUES,
    ),
    ("VpnEcmpSupport", VPN_ECMP_SUPPORT_VALUE_VALUES),
    ("DnsSupport", DNS_SUPPORT_VALUE_VALUES),
    (
        "SecurityGroupReferencingSupport",
        SECURITY_GROUP_REFERENCING_SUPPORT_VALUE_VALUES,
    ),
    ("MulticastSupport", MULTICAST_SUPPORT_VALUE_VALUES),
    ("Igmpv2Support", IGMPV2_SUPPORT_VALUE_VALUES),
    ("StaticSourcesSupport", STATIC_SOURCES_SUPPORT_VALUE_VALUES),
    (
        "AutoAcceptSharedAssociations",
        AUTO_ACCEPT_SHARED_ASSOCIATIONS_VALUE_VALUES,
    ),
];

/// How the transit gateway surface states an option outside the catalog its member publishes:
/// `Value (<value>) for parameter <Member> is invalid.`
///
/// The sentence names the member as the API spells it — upper camel, as those options are
/// declared — and the value the request sent, bounded by the one echo every refusal of this
/// crate quotes a request value through. It states no value set at all.
pub fn transit_gateway_option_refusal_message(member: &str, value: &str) -> String {
    value_for_parameter_is_invalid_message(member, value)
}

/// How EC2's parameter layer states a value it cannot use for ONE parameter: `Value (<value>)
/// for parameter <parameter> is invalid.`
///
/// The bare form of the template every parameter refusal of this API is stated in
/// ([`super::beyond_ascii_parameter_message`] and [`super::length_exceeded_parameter_message`]
/// are the same template with a reason after it): no reason follows, because the sentence states
/// only that the parameter's value is not one the service can use. `parameter` is spelled the way
/// the refusal of THAT parameter was recorded spelling it — the wire name for a member EC2 names
/// in lowerCamel, the API's own spelling where it names it that way — and `value` is what the
/// request sent, bounded by the one echo every refusal of this crate quotes a request value
/// through. The ONE place this sentence is built, so no member's refusal can word the same class
/// a second way.
pub fn value_for_parameter_is_invalid_message(parameter: &str, value: &str) -> String {
    format!(
        "Value ({value}) for parameter {parameter} is invalid.",
        value = echoed_resource_id(value),
    )
}

/// The member the ACTION a network ACL entry takes on the traffic it matches is named by
/// (`CreateNetworkAclEntryRequest$RuleAction`, and the replace's own).
pub const RULE_ACTION_MEMBER: &str = "RuleAction";

/// How EC2 states a `RuleAction` outside the catalog the member publishes: `Value (<value>) for
/// parameter ruleAction is invalid. Not a valid action.`
///
/// The member is named as the WIRE spells it (`ruleAction`, the member's own
/// [`parameter_path`]) and the value is the caller's own, bounded by the one echo every refusal
/// of this crate quotes a request value through; the closing clause states what was wrong with
/// it rather than the actions the member takes.
pub fn rule_action_refusal_message(value: &str) -> String {
    format!(
        "Value ({value}) for parameter {member} is invalid. Not a valid action.",
        value = echoed_resource_id(value),
        member = parameter_path(RULE_ACTION_MEMBER),
    )
}

/// The WIRE name an ACCOUNT-WIDE encryption-control configuration names `member`'s resource type
/// by, or `None` when no resource type of that configuration is named by it.
///
/// Read off the one list of excludable resource types this crate holds
/// (`crate::ops::describe_account_vpc_encryption_control::account_configuration`), so a resource
/// type the model adds is named here too and the refusal carries the spelling the modify's own
/// backstop carries.
fn account_exclusion_member(member: &str) -> Option<&'static str> {
    let wire = parameter_path(member);
    EXCLUDABLE_RESOURCES
        .iter()
        .map(|resource| resource.request_member())
        .find(|named| *named == wire)
}

/// Whether `member` publishing `catalog` is a parameter EC2 refuses under its own
/// [`INVALID_PARAMETER_VALUE`] over AWS's OWN validation clause for the value.
///
/// The one shape of refusal this module cannot word, because the clause is built from the
/// violation the constraint walk reports rather than from the member and the value alone: the
/// CODE is EC2's and the sentence is AWS's, so the boundary states the code and leaves the
/// clause whole (`crate::service::parameter_refusals`). RECORDED for the member a transit
/// gateway's encryption support is named by, whose refusal carries exactly that clause.
///
/// Keyed on the member together with its value set, the way every refusal here is: the two words
/// that catalog publishes are published by many other members of this model, so neither half
/// names the parameter on its own.
pub fn catalog_refused_as_parameter_value_over_the_clause<S: AsRef<str>>(
    member: &str,
    catalog: &[S],
) -> bool {
    member == ENCRYPTION_SUPPORT_MEMBER
        && is_modelled_catalog(catalog, ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES)
}

/// EC2's code and sentence for `value` outside the catalog `member` publishes, or `None` for
/// a parameter whose EC2 wording this service has not recorded.
///
/// `member` is the member as the API spells it — upper camel, the last segment of the path
/// the constraint walk reports ([`super::parameter_member_name`]) or the name a handler
/// resolves the member under — and `catalog` is the value set the member publishes, as the
/// walk reports it or as the generated catalog holds it. The pair is what names the
/// parameter: see this module's own documentation for why neither half does on its own.
pub fn member_catalog_refusal(
    member: &str,
    catalog: &[&str],
    value: &str,
) -> Option<(&'static str, String)> {
    // The instance metadata service's option set is refused in ONE wording across its
    // members, so it is read as the family it is rather than as four arms below.
    if let Some((named, _published, offered)) = METADATA_OPTION_MEMBERS
        .iter()
        .find(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            metadata_option_refusal_message(named, offered, value),
        ));
    }

    // The word-valued members of the application status check surface, refused in ONE wording
    // across the surface, so they are read as the family they are rather than as four arms
    // below.
    if let Some((named, _published, offered)) = APPLICATION_STATUS_CHECK_MEMBERS
        .iter()
        .find(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            application_status_check_refusal_message(named, offered, value),
        ));
    }

    // The ACCOUNT-WIDE instance metadata defaults, whose wider catalogs are a different
    // parameter from the per-instance options above and are refused in their own wording, one
    // for the whole option set.
    if let Some((named, _published, offered)) = METADATA_DEFAULT_MEMBERS
        .iter()
        .find(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            metadata_default_refusal_message(named, offered),
        ));
    }

    // The word-valued members of an instance requirements specification, refused in ONE wording
    // across it — the same wording wherever that specification is carried, a fleet's launch
    // template overrides included.
    if let Some((named, _published, offered)) = INSTANCE_REQUIREMENT_MEMBERS
        .iter()
        .find(|(named, published, _)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            instance_requirement_refusal_message(named, offered, value),
        ));
    }

    // The option members of a transit gateway and of its multicast domains, refused in ONE
    // wording across those surfaces.
    if let Some((named, _published)) = TRANSIT_GATEWAY_OPTION_MEMBERS
        .iter()
        .find(|(named, published)| *named == member && is_modelled_catalog(catalog, published))
    {
        return Some((
            INVALID_PARAMETER_VALUE,
            transit_gateway_option_refusal_message(named, value),
        ));
    }

    match member {
        // The TYPE a fleet is of: EC2 states the types a fleet may be, naming the enum rather
        // than the member the request spells, and echoes no part of the request.
        FLEET_TYPE_MEMBER if is_modelled_catalog(catalog, FLEET_TYPE_VALUES) => {
            Some((INVALID_PARAMETER_VALUE, fleet_type_refusal_message()))
        }
        // The strategy a fleet fills RESERVED capacity in, whose catalog publishes one word:
        // EC2 states that word rather than a value set, and names neither the value the
        // request sent nor a reason.
        RESERVED_CAPACITY_ALLOCATION_STRATEGY_MEMBER
            if is_modelled_catalog(catalog, RESERVED_CAPACITY_ALLOCATION_STRATEGY_VALUES) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                reserved_capacity_allocation_strategy_refusal_message(catalog),
            ))
        }
        // The unit a target capacity is measured in, on a fleet and on the spot placement score
        // read alike: EC2 refuses it in the sentence it words a value it cannot read for ONE
        // member with ([`invalid_value_for_member_message`]), which is the sentence the members
        // of a placement carry too.
        TARGET_CAPACITY_UNIT_TYPE_MEMBER
            if is_modelled_catalog(catalog, TARGET_CAPACITY_UNIT_TYPE_VALUES) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                invalid_value_for_member_message(TARGET_CAPACITY_UNIT_TYPE_MEMBER, value),
            ))
        }
        // The address families an endpoint answers on: EC2 states the types it accepts and
        // echoes no part of the request.
        IP_ADDRESS_TYPE_MEMBER if is_modelled_catalog(catalog, IP_ADDRESS_TYPE_VALUES) => {
            Some((INVALID_PARAMETER_VALUE, ip_address_type_refusal_message()))
        }
        // The action a network ACL entry takes on the traffic it matches.
        RULE_ACTION_MEMBER if is_modelled_catalog(catalog, RULE_ACTION_VALUES) => {
            Some((INVALID_PARAMETER_VALUE, rule_action_refusal_message(value)))
        }
        // The protocols a packet header statement matches: the LIST form of the protocol a
        // Reachability Analyzer path is analyzed for, refused in that surface's one sentence
        // for a member whose value it cannot read — which names the protocol in the singular.
        PACKET_HEADER_PROTOCOLS_MEMBER if is_modelled_catalog(catalog, PROTOCOL_VALUES) => Some((
            INVALID_PARAMETER_VALUE,
            super::network_insights_invalid_member_message(NETWORK_INSIGHTS_PROTOCOL_MEMBER, value),
        )),
        AUTO_RECOVERY_MEMBER
            if is_modelled_catalog(catalog, INSTANCE_AUTO_RECOVERY_STATE_VALUES) =>
        {
            Some((INVALID_PARAMETER_VALUE, auto_recovery_refusal_message(value)))
        }
        // The health a caller reports about an instance: a surface of the original EC2, which
        // names its parameters the way the WIRE spells them, so the value it cannot read is
        // stated for that spelling of the member in the sentence EC2's parameter layer words a
        // value it cannot read for one member with.
        REPORT_STATUS_MEMBER if is_modelled_catalog(catalog, REPORT_STATUS_TYPE_VALUES) => Some((
            INVALID_PARAMETER_VALUE,
            invalid_value_for_member_message(&parameter_path(REPORT_STATUS_MEMBER), value),
        )),
        // The two tenancy catalogs of this model publish the same words, and a member named
        // `Tenancy` carries one of them whichever shape it sits on, so either spelling of the
        // catalog is the same parameter. A word the member does not publish is a value EC2's
        // parameter layer cannot read, which it states in the template every refused parameter
        // value of this API is stated in ([`value_for_parameter_is_invalid_message`]), naming the
        // member as the WIRE spells it — and under the code its clients branch on for a parameter
        // value, rather than the code that says a published tenancy conflicts with the resource
        // it was asked for ([`invalid_tenancy`]).
        TENANCY_MEMBER
            if [TENANCY_VALUES, HOST_TENANCY_VALUES]
                .iter()
                .any(|published| is_modelled_catalog(catalog, published)) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                value_for_parameter_is_invalid_message(&parameter_path(TENANCY_MEMBER), value),
            ))
        }
        // The ARCHITECTURE an AMI is registered for, and the one an imported instance is
        // launched as: EC2 refuses a word that member does not publish in the sentence its
        // parameter layer words a value it cannot read for ONE member with
        // ([`invalid_value_for_member_message`]), naming the member as the WIRE spells it and
        // stating no value set at all.
        ARCHITECTURE_MEMBER
            if [ARCHITECTURE_VALUES_VALUES, ARCHITECTURE_TYPE_VALUES]
                .iter()
                .any(|published| is_modelled_catalog(catalog, published)) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                invalid_value_for_member_message(&parameter_path(ARCHITECTURE_MEMBER), value),
            ))
        }
        // The affinity between an instance and its Dedicated Host is the other word-valued
        // member of a placement, refused in that same sentence under the code EC2 publishes
        // for THAT member, exactly as a tenancy is.
        AFFINITY_MEMBER if is_modelled_catalog(catalog, AFFINITY_VALUES) => Some((
            INVALID_AFFINITY,
            invalid_value_for_member_message(AFFINITY_MEMBER, value),
        )),
        // The strategy and the level it spreads over are two halves of ONE specification —
        // "determines how placement groups spread instances" is only read for a spread group
        // — and EC2 refuses either of them with the one sentence about that specification.
        PLACEMENT_STRATEGY_MEMBER if is_modelled_catalog(catalog, PLACEMENT_STRATEGY_VALUES) => {
            Some((
                INVALID_PARAMETER_VALUE,
                PLACEMENT_STRATEGY_REFUSAL_MESSAGE.to_string(),
            ))
        }
        SPREAD_LEVEL_MEMBER if is_modelled_catalog(catalog, SPREAD_LEVEL_VALUES) => Some((
            INVALID_PARAMETER_VALUE,
            PLACEMENT_STRATEGY_REFUSAL_MESSAGE.to_string(),
        )),
        VOLUME_TYPE_MEMBER if is_modelled_catalog(catalog, VOLUME_TYPE_VALUES) => Some((
            UNKNOWN_VOLUME_TYPE,
            unknown_volume_type_message(value),
        )),
        // The unit a supportability score's capacity is asked in, and the dimension a
        // capacity-manager report is narrowed by: the two word-valued members of the capacity
        // manager's read surface whose refusal AWS was recorded wording, each in its own
        // sentence.
        CAPACITY_UNIT_MEMBER if is_modelled_catalog(catalog, CAPACITY_UNIT_VALUES) => Some((
            INVALID_PARAMETER_VALUE,
            capacity_unit_refusal_message(value),
        )),
        FILTER_BY_DIMENSION_MEMBER if is_modelled_catalog(catalog, FILTER_BY_DIMENSION_VALUES) => {
            Some((
                INVALID_PARAMETER_VALUE,
                filter_by_dimension_refusal_message(value),
            ))
        }
        SECONDARY_NETWORK_TYPE_MEMBER
            if is_modelled_catalog(catalog, SECONDARY_NETWORK_TYPE_VALUES) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                secondary_network_type_refusal_message(value),
            ))
        }
        COPY_TAGS_FROM_SOURCE_MEMBER
            if is_modelled_catalog(catalog, COPY_TAGS_FROM_SOURCE_VALUES) =>
        {
            Some((
                INVALID_PARAMETER_VALUE,
                copy_tags_from_source_refusal_message(),
            ))
        }
        // The DNS record type of an endpoint is the second member of the VPC endpoint surface
        // EC2 answers a code of its OWN for, beside the endpoint type itself.
        DNS_RECORD_IP_TYPE_MEMBER if is_modelled_catalog(catalog, DNS_RECORD_IP_TYPE_VALUES) => {
            Some((
                INVALID_DNS_RECORD_IP_TYPE,
                unrecognized_dns_record_ip_type_message(value),
            ))
        }
        // The disk image format a VM EXPORT writes its image in: that surface states the format
        // it was given is not one it reads and then lists the formats it does read, naming no
        // value of the request at all ([`super::invalid_disk_image_format_message`]) — the one
        // sentence every call of this service that reads a disk image format answers, which is
        // why the value is dropped here.
        DISK_IMAGE_FORMAT_MEMBER
            if is_modelled_catalog(catalog, crate::ops::types::DISK_IMAGE_FORMAT_VALUES) =>
        {
            Some((
                INVALID_PARAMETER,
                super::invalid_disk_image_format_message(&super::DISK_IMAGE_FORMATS_AS_WORDED),
            ))
        }
        // The protocol a Reachability Analyzer path is analyzed for: that surface states every
        // member whose value it cannot read in ONE sentence
        // ([`super::network_insights_invalid_member_message`]), which is what its address and id
        // members are refused with too, so the protocol is refused in it as well.
        NETWORK_INSIGHTS_PROTOCOL_MEMBER if is_modelled_catalog(catalog, PROTOCOL_VALUES) => {
            Some((
                INVALID_PARAMETER_VALUE,
                super::network_insights_invalid_member_message(
                    NETWORK_INSIGHTS_PROTOCOL_MEMBER,
                    value,
                ),
            ))
        }
        // The type of events a fleet's history is narrowed to. The two history surfaces of this
        // model publish DIFFERENT catalogs of event types under this one member — an EC2 Fleet's
        // and a Spot Fleet's — and EC2 refuses a value outside either of them by naming the
        // member and the value alone, so either catalog is the same parameter, the way either
        // tenancy catalog is above.
        EVENT_TYPE_MEMBER
            if [FLEET_EVENT_TYPE_VALUES, EVENT_TYPE_VALUES]
                .iter()
                .any(|published| is_modelled_catalog(catalog, published)) =>
        {
            Some((INVALID_PARAMETER, event_type_refusal_message(value)))
        }
        // The mode a snapshot is locked in is the one catalog refusal of this model EC2 answers
        // its generic invalid-request code for, over AWS's own validation clause for the value:
        // the clause is the sentence, and what this service states beside it is the ORDER that
        // clause offers the modes in ([`LOCK_MODE_OFFERED_WORDS`]).
        LOCK_MODE_MEMBER if is_modelled_catalog(catalog, LOCK_MODE_VALUES) => {
            Some((INVALID_REQUEST, lock_mode_refusal_message(value)))
        }
        // Whether a zone group is opted in to: EC2 answers a code of its OWN for that member
        // ([`INVALID_OPT_IN_STATUS`]) over the sentence it words for the setting, which offers
        // the statuses a caller may ask for and echoes no part of the request.
        OPT_IN_STATUS_MEMBER
            if is_modelled_catalog(catalog, MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES) =>
        {
            Some((INVALID_OPT_IN_STATUS, opt_in_status_refusal_message()))
        }
        // The group a permission is granted to or taken from, on every attribute whose items
        // name one — a snapshot's create volume permissions, an AMI's launch permissions, an
        // FPGA image's load permissions. EC2 answers the code it publishes for an attribute item
        // it cannot use ([`INVALID_AMI_ATTRIBUTE_ITEM_VALUE`]) over the terse sentence that
        // names the parameter as the wire spells the list of groups and the value the request
        // sent.
        PERMISSION_GROUP_MEMBER if is_modelled_catalog(catalog, PERMISSION_GROUP_VALUES) => Some((
            INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
            permission_group_refusal_message(value),
        )),
        // The exclusions of the VPC Encryption Control surface, whose members are the ones
        // SUFFIXED `Exclusion`: each says whether one resource type's traffic is excluded from
        // encryption enforcement, and they publish the one catalog
        // `VpcEncryptionControlExclusionStateInput` holds — a value set other members of this
        // model publish too, so the member's own name is what KEYS the refusal here, the way
        // every other one is keyed. The sentence itself names no member and no value: EC2
        // states the rule for the exclusion parameters as a CLASS
        // ([`exclusions_refusal_message`]).
        _ if member.ends_with(EXCLUSION_MEMBER_SUFFIX)
            && is_modelled_catalog(
                catalog,
                crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES,
            ) =>
        {
            Some((INVALID_PARAMETER_VALUE, exclusions_refusal_message()))
        }
        // The same exclusions on the ACCOUNT-WIDE configuration, where each resource type is
        // named by a member of its own rather than by a suffixed one
        // ([`account_exclusion_member`]): that surface states the parameter and the value the
        // request sent, where the per-VPC one states the class, so each is refused in its own
        // sentence under one code.
        _ if account_exclusion_member(member).is_some()
            && is_modelled_catalog(
                catalog,
                crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES,
            ) =>
        {
            account_exclusion_member(member).map(|named| {
                (
                    INVALID_PARAMETER_VALUE,
                    exclusion_state_refusal_message(named, value),
                )
            })
        }
        _ => None,
    }
}

/// Refuse `value` for a `member` whose catalog does not hold it: EC2's own code and sentence
/// for that parameter where this service has recorded them ([`member_catalog_refusal`]), and
/// the generic per-parameter clause this crate words an unpublished value with otherwise
/// ([`super::unpublished_word_message`]).
///
/// The handler half of the boundary's own wording, so a value this service resolves against a
/// catalog itself is refused exactly as the constraint walk would have refused it.
pub fn unpublished_value_refusal<E>(
    member: &str,
    catalog: &'static [&'static str],
    value: &str,
) -> Scaffolded<E> {
    match member_catalog_refusal(member, catalog, value) {
        Some((code, message)) => Scaffolded::service_error(code, 400, message),
        None => invalid_parameter_value(unpublished_word_message(member, value, catalog)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence each recorded parameter is refused in, over a value outside its catalog:
    /// the fixed text is EC2's and the variable part is the caller's own.
    #[test]
    fn each_recorded_member_is_refused_in_ec2s_own_words() {
        // (the member, its catalog, a value outside it, the code, the sentence)
        let rows: [(&str, &[&str], &str, &str, &str); 42] = [
            (
                RESERVED_CAPACITY_ALLOCATION_STRATEGY_MEMBER,
                RESERVED_CAPACITY_ALLOCATION_STRATEGY_VALUES,
                "lowest-price",
                INVALID_PARAMETER_VALUE,
                "AllocationStrategy must be \"prioritized\"",
            ),
            (
                TARGET_CAPACITY_UNIT_TYPE_MEMBER,
                TARGET_CAPACITY_UNIT_TYPE_VALUES,
                "cores",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'cores' for TargetCapacityUnitType.",
            ),
            (
                PACKET_HEADER_PROTOCOLS_MEMBER,
                PROTOCOL_VALUES,
                "icmp",
                INVALID_PARAMETER_VALUE,
                "Protocol (icmp) is not valid",
            ),
            (
                "CpuManufacturers",
                CPU_MANUFACTURER_VALUES,
                "arm",
                INVALID_PARAMETER_VALUE,
                "The value 'arm' for CpuManufacturers is not valid. Valid values: [intel, amd, \
                 amazon-web-services, apple]",
            ),
            (
                "LocalStorage",
                LOCAL_STORAGE_VALUES,
                "none",
                INVALID_PARAMETER_VALUE,
                "The value 'none' for LocalStorage is not valid. Valid values: [included, \
                 required, excluded]",
            ),
            (
                "VirtualizationTypes",
                VIRTUALIZATION_TYPE_VALUES,
                "pv",
                INVALID_PARAMETER_VALUE,
                "The value 'pv' for VirtualizationTypes is not valid. Valid values: [hvm, \
                 paravirtual]",
            ),
            (
                IP_ADDRESS_TYPE_MEMBER,
                IP_ADDRESS_TYPE_VALUES,
                "ipv5",
                INVALID_PARAMETER_VALUE,
                "The value for ipAddressType isn't valid. Valid values: ipv4, ipv6, dualstack",
            ),
            (
                HTTP_ENDPOINT_MEMBER,
                DEFAULT_INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
                "enable",
                INVALID_PARAMETER_VALUE,
                "Invalid value for HttpEndpoint. Expected \"enabled\", \"disabled\", or \
                 \"no-preference\".",
            ),
            (
                HTTP_TOKENS_MEMBER,
                METADATA_DEFAULT_HTTP_TOKENS_STATE_VALUES,
                "Required",
                INVALID_PARAMETER_VALUE,
                "Invalid value for HttpTokens. Expected \"optional\", \"required\", or \
                 \"no-preference\".",
            ),
            (
                "VpcLattice",
                crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES,
                "exclude",
                INVALID_PARAMETER_VALUE,
                "Value (exclude) for parameter vpcLattice is invalid. Must be one of: enable, \
                 disable",
            ),
            (
                "Igmpv2Support",
                IGMPV2_SUPPORT_VALUE_VALUES,
                "enabled",
                INVALID_PARAMETER_VALUE,
                "Value (enabled) for parameter Igmpv2Support is invalid.",
            ),
            (
                "DnsSupport",
                DNS_SUPPORT_VALUE_VALUES,
                "enabled",
                INVALID_PARAMETER_VALUE,
                "Value (enabled) for parameter DnsSupport is invalid.",
            ),
            (
                RULE_ACTION_MEMBER,
                RULE_ACTION_VALUES,
                "reject",
                INVALID_PARAMETER_VALUE,
                "Value (reject) for parameter ruleAction is invalid. Not a valid action.",
            ),
            (
                HTTP_TOKENS_MEMBER,
                HTTP_TOKENS_STATE_VALUES,
                "requires",
                INVALID_PARAMETER_VALUE,
                "A value of 'requires' is not valid for HttpTokens. Specify either 'optional' \
                 or 'required' and try again.",
            ),
            (
                HTTP_ENDPOINT_MEMBER,
                INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
                "enable",
                INVALID_PARAMETER_VALUE,
                "A value of 'enable' is not valid for HttpEndpoint. Specify either 'enabled' \
                 or 'disabled' and try again.",
            ),
            (
                HTTP_PROTOCOL_IPV6_MEMBER,
                INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
                "ipv6",
                INVALID_PARAMETER_VALUE,
                "A value of 'ipv6' is not valid for HttpProtocolIpv6. Specify either 'enabled' \
                 or 'disabled' and try again.",
            ),
            (
                INSTANCE_METADATA_TAGS_MEMBER,
                INSTANCE_METADATA_TAGS_STATE_VALUES,
                "on",
                INVALID_PARAMETER_VALUE,
                "A value of 'on' is not valid for InstanceMetadataTags. Specify either \
                 'enabled' or 'disabled' and try again.",
            ),
            (
                AUTO_RECOVERY_MEMBER,
                INSTANCE_AUTO_RECOVERY_STATE_VALUES,
                "enabled",
                INVALID_PARAMETER_VALUE,
                "\"enabled\" is an invalid option for auto recovery. Specify \"default\" or \
                 \"disabled\" and try again.",
            ),
            (
                TENANCY_MEMBER,
                HOST_TENANCY_VALUES,
                "shared",
                INVALID_PARAMETER_VALUE,
                "Value (shared) for parameter tenancy is invalid.",
            ),
            (
                TENANCY_MEMBER,
                TENANCY_VALUES,
                "shared",
                INVALID_PARAMETER_VALUE,
                "Value (shared) for parameter tenancy is invalid.",
            ),
            (
                ARCHITECTURE_MEMBER,
                ARCHITECTURE_VALUES_VALUES,
                "sparc64",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'sparc64' for architecture.",
            ),
            (
                ARCHITECTURE_MEMBER,
                ARCHITECTURE_TYPE_VALUES,
                "sparc64",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'sparc64' for architecture.",
            ),
            (
                AFFINITY_MEMBER,
                AFFINITY_VALUES,
                "sticky",
                INVALID_AFFINITY,
                "Invalid value 'sticky' for Affinity.",
            ),
            (
                PLACEMENT_STRATEGY_MEMBER,
                PLACEMENT_STRATEGY_VALUES,
                "clustered",
                INVALID_PARAMETER_VALUE,
                "The placement strategy is invalid.",
            ),
            (
                SPREAD_LEVEL_MEMBER,
                SPREAD_LEVEL_VALUES,
                "cabinet",
                INVALID_PARAMETER_VALUE,
                "The placement strategy is invalid.",
            ),
            (
                VOLUME_TYPE_MEMBER,
                VOLUME_TYPE_VALUES,
                "gp4",
                UNKNOWN_VOLUME_TYPE,
                "Unsupported volume type 'gp4' for volume creation.",
            ),
            (
                "EgressOnlyInternetGatewayExclusion",
                crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES,
                "maybe",
                INVALID_PARAMETER_VALUE,
                "Exclusions must be one of: [enable, disable]",
            ),
            (
                "Aggregation",
                AGGREGATION_STATUS_ENUM_VALUES,
                "partial",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'partial' for parameter Aggregation. Allowed values: [included, \
                 excluded].",
            ),
            (
                "IpScope",
                IP_SCOPE_ENUM_VALUES,
                "public",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'public' for parameter IpScope. Allowed values: [private].",
            ),
            (
                "IpVersion",
                IP_VERSION_ENUM_VALUES,
                "ipv5",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'ipv5' for parameter IpVersion. Allowed values: [ipv4, ipv6].",
            ),
            (
                "Protocol",
                NETWORK_PROTOCOL_ENUM_VALUES,
                "HTTP2",
                INVALID_PARAMETER_VALUE,
                "Invalid value 'HTTP2' for parameter Protocol. Allowed values: [http, https].",
            ),
            (
                CAPACITY_UNIT_MEMBER,
                CAPACITY_UNIT_VALUES,
                "cores",
                INVALID_PARAMETER_VALUE,
                "The value 'cores' for CapacityUnit isn't valid. Valid values: vcpus, instances.",
            ),
            (
                FILTER_BY_DIMENSION_MEMBER,
                FILTER_BY_DIMENSION_VALUES,
                "instance-size",
                INVALID_PARAMETER_VALUE,
                "The FilterBy dimension(s) 'instance-size' aren't valid.",
            ),
            (
                SECONDARY_NETWORK_TYPE_MEMBER,
                SECONDARY_NETWORK_TYPE_VALUES,
                "efa",
                INVALID_PARAMETER_VALUE,
                "Invalid secondary network type efa. The secondary network type must be one of \
                 the following: [rdma]",
            ),
            (
                COPY_TAGS_FROM_SOURCE_MEMBER,
                COPY_TAGS_FROM_SOURCE_VALUES,
                "snapshot",
                INVALID_PARAMETER_VALUE,
                "CopyTagsFromSource parameter must be volume.",
            ),
            (
                DNS_RECORD_IP_TYPE_MEMBER,
                DNS_RECORD_IP_TYPE_VALUES,
                "ipv7",
                INVALID_DNS_RECORD_IP_TYPE,
                "Unrecognized VPC Endpoint Dns Record IP Type ipv7, expected one of [ipv4, ipv6, \
                 dualstack, service-defined]",
            ),
            (
                NETWORK_INSIGHTS_PROTOCOL_MEMBER,
                PROTOCOL_VALUES,
                "icmp",
                INVALID_PARAMETER_VALUE,
                "Protocol (icmp) is not valid",
            ),
            (
                EVENT_TYPE_MEMBER,
                FLEET_EVENT_TYPE_VALUES,
                "fleet-changes",
                INVALID_PARAMETER,
                "The EventType fleet-changes is invalid.",
            ),
            (
                EVENT_TYPE_MEMBER,
                EVENT_TYPE_VALUES,
                "fleet-change",
                INVALID_PARAMETER,
                "The EventType fleet-change is invalid.",
            ),
            (
                LOCK_MODE_MEMBER,
                LOCK_MODE_VALUES,
                "complianc",
                INVALID_REQUEST,
                "1 validation error detected: Value 'complianc' at 'lockMode' failed to satisfy \
                 constraint: Member must satisfy enum value set: [governance, compliance]",
            ),
            (
                OPT_IN_STATUS_MEMBER,
                MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES,
                "opt-in",
                INVALID_OPT_IN_STATUS,
                "Invalid opt-in status provided, valid options are opted-in/not-opted-in.",
            ),
            (
                PERMISSION_GROUP_MEMBER,
                PERMISSION_GROUP_VALUES,
                "everyone",
                INVALID_AMI_ATTRIBUTE_ITEM_VALUE,
                "UserGroup everyone",
            ),
        ];

        for (member, catalog, value, code, message) in rows {
            let answered = member_catalog_refusal(member, catalog, value);
            assert_eq!(
                answered.as_ref().map(|(code, message)| (*code, message.as_str())),
                Some((code, message)),
                "case {member}={value:?}: expected {:?}, got {answered:?}",
                (code, message)
            );
        }
    }

    /// A member this service has recorded no wording for keeps the generic clause, and so
    /// does a member whose name is recorded but whose catalog is another parameter's: the
    /// pair is what names a parameter.
    #[test]
    fn an_unrecorded_member_or_catalog_is_not_worded_here() {
        assert_eq!(
            member_catalog_refusal("HostResourceGroupArn", &["default", "host"], "pinned"),
            None,
            "a member with no recorded wording keeps the generic clause"
        );
        assert_eq!(
            member_catalog_refusal(HTTP_TOKENS_MEMBER, SPREAD_LEVEL_VALUES, "cabinet"),
            None,
            "a recorded member name with another parameter's catalog is another parameter"
        );
        assert_eq!(
            member_catalog_refusal(TENANCY_MEMBER, &["dedicated", "default"], "host"),
            None,
            "a tenancy catalog of another surface is another parameter"
        );
        assert_eq!(
            member_catalog_refusal(
                HTTP_TOKENS_ENFORCED_MEMBER,
                INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
                "enable"
            ),
            None,
            "an account-wide member carrying a per-instance catalog is another parameter"
        );
    }

    /// The member whose refusal is EC2's CODE over AWS's own clause is recognised by the pair,
    /// and another member publishing the same two words is not.
    #[test]
    fn only_the_recorded_member_is_refused_over_awss_own_clause() {
        // (case, the member, its catalog, whether EC2's code is stated over AWS's clause)
        let rows: [(&str, &str, &[&str], bool); 3] = [
            (
                "a transit gateway's encryption support",
                ENCRYPTION_SUPPORT_MEMBER,
                ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES,
                true,
            ),
            (
                "another member publishing the same two words",
                "DnsSupport",
                ENCRYPTION_SUPPORT_OPTION_VALUE_VALUES,
                false,
            ),
            (
                "the recorded member with another parameter's catalog",
                ENCRYPTION_SUPPORT_MEMBER,
                LOCK_MODE_VALUES,
                false,
            ),
        ];

        for (case, member, catalog, expected) in rows {
            let answered = catalog_refused_as_parameter_value_over_the_clause(member, catalog);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }

    /// Every word an offered-words sentence states is a word the member's own catalog
    /// publishes, and every word of that catalog is offered.
    ///
    /// The sentences state those words as EC2's fixed text — AWS does not offer them in the
    /// order the model declares them in — so this is what ties them to the model: a catalog
    /// that grows a word, or loses one, fails here rather than leaving a sentence that offers
    /// a word the service does not accept.
    #[test]
    fn every_offered_word_is_one_the_catalog_publishes() {
        // (the member, its catalog, the words its sentence offers, the quote they are in)
        let mut rows: Vec<(&str, &[&str], &str, char)> = METADATA_OPTION_MEMBERS
            .iter()
            .map(|(member, catalog, offered)| (*member, *catalog, *offered, '\''))
            .collect();
        rows.extend(
            METADATA_DEFAULT_MEMBERS
                .iter()
                .map(|(member, catalog, offered)| (*member, *catalog, *offered, '"')),
        );
        rows.push((
            AUTO_RECOVERY_MEMBER,
            INSTANCE_AUTO_RECOVERY_STATE_VALUES,
            AUTO_RECOVERY_OFFERED_WORDS,
            '"',
        ));

        for (member, catalog, offered, quote) in rows {
            let stated: ::std::collections::BTreeSet<&str> = offered
                .split(quote)
                .filter(|word| catalog.contains(word))
                .collect();
            let published: ::std::collections::BTreeSet<&str> = catalog.iter().copied().collect();
            assert_eq!(
                stated, published,
                "case {member}: the sentence offers {offered:?}, which is not the catalog \
                 {catalog:?}"
            );
        }
    }

    /// The same rule for the opt-in statuses, whose sentence offers its words separated by a
    /// SLASH ([`OPT_IN_STATUS_OFFERED_WORDS`]): every word it states is one the member's catalog
    /// publishes, and every word of that catalog is stated.
    #[test]
    fn every_opt_in_status_offered_is_one_the_catalog_publishes() {
        let published: ::std::collections::BTreeSet<&str> =
            MODIFY_AVAILABILITY_ZONE_OPT_IN_STATUS_VALUES
                .iter()
                .copied()
                .collect();
        let stated: ::std::collections::BTreeSet<&str> =
            OPT_IN_STATUS_OFFERED_WORDS.split('/').collect();
        assert_eq!(
            stated, published,
            "the sentence offers {OPT_IN_STATUS_OFFERED_WORDS:?}, which is not the catalog \
             {published:?}"
        );
    }

    /// The same rule for the EXCLUSION states, whose sentence offers its words UNQUOTED and
    /// comma-separated ([`EXCLUSION_STATE_OFFERED_WORDS`]): every word it states is one the
    /// member's catalog publishes, and every word of that catalog is stated.
    #[test]
    fn every_exclusion_state_offered_is_one_the_catalog_publishes() {
        let published: ::std::collections::BTreeSet<&str> =
            crate::ops::types::VPC_ENCRYPTION_CONTROL_EXCLUSION_STATE_INPUT_VALUES
                .iter()
                .copied()
                .collect();
        let stated: ::std::collections::BTreeSet<&str> =
            EXCLUSION_STATE_OFFERED_WORDS.split(", ").collect();
        assert_eq!(
            stated, published,
            "the sentence offers {EXCLUSION_STATE_OFFERED_WORDS:?}, which is not the catalog \
             {published:?}"
        );
    }

    /// The same rule for the surfaces whose sentence offers its words comma-separated: every
    /// word each sentence states is one the member's own catalog publishes, and every word of
    /// that catalog is stated.
    #[test]
    fn every_comma_separated_offered_word_is_one_the_catalog_publishes() {
        // (what the sentence belongs to, its catalog, the words it offers)
        let mut rows: Vec<(&str, &[&str], &str)> = APPLICATION_STATUS_CHECK_MEMBERS
            .iter()
            .map(|(member, catalog, offered)| (*member, *catalog, *offered))
            .collect();
        rows.push((
            CAPACITY_UNIT_MEMBER,
            CAPACITY_UNIT_VALUES,
            CAPACITY_UNIT_OFFERED_WORDS,
        ));
        rows.push((
            DNS_RECORD_IP_TYPE_MEMBER,
            DNS_RECORD_IP_TYPE_VALUES,
            DNS_RECORD_IP_TYPES_OFFERED,
        ));
        rows.push((LOCK_MODE_MEMBER, LOCK_MODE_VALUES, LOCK_MODE_OFFERED_WORDS));
        rows.push((
            IP_ADDRESS_TYPE_MEMBER,
            IP_ADDRESS_TYPE_VALUES,
            IP_ADDRESS_TYPES_OFFERED,
        ));
        rows.extend(
            INSTANCE_REQUIREMENT_MEMBERS
                .iter()
                .map(|(member, catalog, offered)| (*member, *catalog, *offered)),
        );

        for (member, catalog, offered) in rows {
            let stated: ::std::collections::BTreeSet<&str> = offered.split(", ").collect();
            let published: ::std::collections::BTreeSet<&str> = catalog.iter().copied().collect();
            assert_eq!(
                stated, published,
                "case {member}: the sentence offers {offered:?}, which is not the catalog \
                 {catalog:?}"
            );
        }
    }

    /// The sentence that states a member's ONE legal value states it because the catalog holds
    /// exactly one: a catalog that grew a second word fails here rather than leaving a sentence
    /// that states one of two.
    #[test]
    fn the_reserved_capacity_strategy_catalog_publishes_one_word() {
        assert_eq!(
            RESERVED_CAPACITY_ALLOCATION_STRATEGY_VALUES.len(),
            1,
            "the sentence states one word, but the catalog publishes \
             {RESERVED_CAPACITY_ALLOCATION_STRATEGY_VALUES:?}"
        );
    }

    /// Which member a catalog violation names: the member itself, and for an entry of a LIST the
    /// list it is an entry of — the parameter a caller has to fix.
    #[test]
    fn a_list_entrys_catalog_violation_names_the_list() {
        // (the path the walk reports, the member it names)
        let rows: [(&str, &str); 5] = [
            ("ipAddressType", "IpAddressType"),
            ("reservedCapacityOptions.allocationStrategy", "AllocationStrategy"),
            ("instanceRequirements.cpuManufacturers.1.member", "CpuManufacturers"),
            (
                "matchPaths.1.member.destination.packetHeaderStatement.protocols.2.member",
                "Protocols",
            ),
            ("architectureTypes.3.member", "ArchitectureTypes"),
        ];

        for (path, expected) in rows {
            let named = catalog_member_name(path);
            assert_eq!(
                named, expected,
                "case {path:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// Every member of the account-wide encryption control configuration is named here by the
    /// spelling the WIRE uses, read off the one list of excludable resource types.
    #[test]
    fn every_account_exclusion_member_is_named_by_its_wire_spelling() {
        for resource in EXCLUDABLE_RESOURCES {
            let wire = resource.request_member();
            let named = account_exclusion_member(&crate::state::parameter_member_name(wire));
            assert_eq!(
                named,
                Some(wire),
                "case {wire:?}: the member the API spells it as names no resource type"
            );
        }
        assert_eq!(
            account_exclusion_member("EgressOnlyInternetGatewayExclusion"),
            None,
            "a per-VPC exclusion member is not an account-wide one"
        );
    }

    /// The two sentences that offer a SUBSET of the catalog their member publishes — the
    /// secondary network types AWS offers, and the one word a multi-volume snapshot copies its
    /// tags from — state only words that catalog holds.
    ///
    /// The converse does NOT hold for these two: AWS offers one secondary network type where
    /// the model publishes two, so this is what ties the written-out words to the model — a
    /// catalog that renamed the word fails here rather than leaving a sentence offering a
    /// spelling the service does not accept.
    #[test]
    fn every_offered_subset_word_is_one_the_catalog_publishes() {
        for offered in SECONDARY_NETWORK_TYPES_OFFERED {
            assert!(
                SECONDARY_NETWORK_TYPE_VALUES.contains(offered),
                "case {offered}: the sentence offers a secondary network type the catalog \
                 {SECONDARY_NETWORK_TYPE_VALUES:?} does not publish"
            );
        }
        assert!(
            COPY_TAGS_FROM_SOURCE_VALUES.contains(&COPY_TAGS_FROM_SOURCE_VOLUME),
            "the sentence states {COPY_TAGS_FROM_SOURCE_VOLUME:?}, which the catalog \
             {COPY_TAGS_FROM_SOURCE_VALUES:?} does not publish"
        );
    }
}
