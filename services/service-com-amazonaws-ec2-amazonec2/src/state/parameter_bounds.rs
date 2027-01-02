// SPDX-License-Identifier: CC0-1.0

//! The published parameter bounds this service has to enforce by hand, and the sentences
//! EC2 refuses a request that violates one with.
//!
//! EC2 models no error shapes and puts no `@range` on most of the members it publishes a
//! valid range for, so both the bound and its refusal live in the handlers. A refusal is
//! part of the contract a caller programs against — a client that reads the limit out of
//! the message, or branches on the code, has to see what the real service says — so the
//! sentence a handler answers is EC2's own for that violation CLASS, carrying the bound
//! that operation publishes, never a description of the limit composed here.
//!
//! One definition per class, so two operations cannot word the same refusal differently.

use super::*;

/// The smallest page an operation that publishes no larger minimum will serve: one item.
/// A page of NONE is not a page, so zero and below is refused whatever else an operation
/// publishes.
pub const SMALLEST_PAGE_SIZE: i32 = 1;

/// The name EC2 reports a `Filters` entry that names no filter at all by.
///
/// An entry carrying values but no `Name` is still an entry the operation cannot use, and
/// the refusal has to say WHICH entry: EC2 names the absent one rather than quoting an
/// empty name, so an operator can see what the request actually sent.
pub const UNNAMED_FILTER: &str = "null";

/// The filter a `Filters` entry NAMES, as the refusals of this service quote it: the name the
/// request gave, or [`UNNAMED_FILTER`] when the request carried no `Name` for the entry at all.
///
/// An entry that gives a filter's values and no name — the request a caller sends by forgetting
/// the name — names NO filter, and EC2 quotes the absent name rather than leaving the quotes
/// empty. The ONE reading of that member, so no two reads of this crate can quote an unnamed
/// entry differently, and the name answered is always one the refusal can state. A `Name` the
/// request DID carry is quoted as it stands, whatever it holds.
pub fn named_filter(name: Option<&str>) -> &str {
    name.unwrap_or(UNNAMED_FILTER)
}

/// How EC2 refuses a page size below the smallest one an operation publishes: HTTP 400
/// `InvalidParameterValue`, in the sentence [`max_results_below_bound_message`] words —
/// the value the request sent, in spaced parentheses, and the minimum that operation's
/// `MaxResults` publishes.
///
/// The one constructor every hand-enforced page-size floor of this crate answers through,
/// so the code and the wording of that refusal cannot drift between operations. Both
/// variable parts come from the request and from the operation's own published minimum, so
/// an operation whose minimum differs is refused with its own bound rather than with a
/// number copied from another.
pub fn max_results_below_published_minimum<E>(
    value: i32,
    minimum: i32,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(max_results_below_bound_message(
        &value.to_string(),
        &minimum.to_string(),
    ))
}

/// How EC2 states a parameter the request left out: `The request must include the <Member>
/// parameter. Add the required parameter and retry the request.`
///
/// One of the two sentences EC2's `MissingParameter` carries — the one the input validation of
/// the surfaces added to EC2 after it words, naming the member as the MODEL declares it, the
/// rest being fixed text, so nothing of one run's request is written into the template. Answered
/// both by a handler that resolves an absent member itself ([`missing_required_parameter`]) and
/// by the refusal override for the `@required` members the boundary resolves
/// ([`absent_required_member_message`]), so the two cannot word it differently.
pub fn missing_required_parameter_message(member: &str) -> String {
    format!(
        "The request must include the {member} parameter. Add the required parameter and retry \
         the request."
    )
}

/// How EC2 refuses a value a member's INTEGER type cannot read: `Invalid integer value
/// <value>`.
///
/// Fixed text — `Invalid integer value ` — and one variable part, the value the REQUEST wrote
/// under that member, bounded the way every echoed caller-chosen value of this crate is
/// ([`echoed_resource_id`]). The sentence names neither the member nor the form it expected: a
/// value that is no integer at all is refused for what it IS, and EC2 answers it under
/// [`INVALID_PARAMETER_VALUE`] — the code a client branches on for a parameter it must fix —
/// rather than under the code the framework's reader gives a body it could not read.
///
/// The ONE definition of that sentence, answered by the one screen this service reads an
/// integer parameter through ([`crate::service::integer_parameters`]), so every operation that
/// declares an integer member refuses an unreadable value identically.
pub fn invalid_integer_value_message(value: &str) -> String {
    format!("Invalid integer value {}", echoed_resource_id(value))
}

/// The INTEGER LITERAL form a value has to be inside for a member the model declares as an
/// integer: an optional sign and decimal digits.
///
/// The framework describes a refused value STRUCTURALLY — the rule it failed, out of a closed
/// vocabulary this crate cannot extend
/// (`aws_smithy_schema_server::constraints::ViolationKind`) — and leaves the words to the
/// service, so a value outside this form is reported as the form it failed and read back under
/// this same key where the refusal is worded
/// ([`crate::service::parameter_refusals`]). Written as the pattern that form is, so a reader
/// of either side sees what was asked of the value.
pub const INTEGER_LITERAL_FORM: &str = "^-?[0-9]+$";

/// Whether `value` is inside [`INTEGER_LITERAL_FORM`] as the ec2Query reader reads one: the
/// text, with surrounding whitespace ignored the way that reader ignores it, parses as an
/// integer the member's declared width can hold.
///
/// `bits` is the width the model declares for the member — 8, 16, 32 or 64 — so the screen
/// answers for the value AND the type that carries it: a value no integer type could read and
/// one too large for the member's own type are the same mistake to a caller, which is a value
/// that member cannot be given.
pub fn is_integer_literal_of_width(value: &str, bits: u32) -> bool {
    let Ok(read) = value.trim().parse::<i64>() else {
        return false;
    };
    match bits {
        8 => i8::try_from(read).is_ok(),
        16 => i16::try_from(read).is_ok(),
        32 => i32::try_from(read).is_ok(),
        _ => true,
    }
}

/// How EC2 refuses a member's value outside the inclusive range that member publishes:
/// HTTP 400 `InvalidParameterValue`, "Value (`<value>`) for parameter `<member>` is
/// invalid. Valid values are from `<min>` to `<max>`."
///
/// The ONE definition of that sentence, so two operations holding different members to their
/// own published bounds cannot word one refusal differently. Every variable part comes from
/// the request and from the member's own published bounds, so nothing of one run is written
/// into the template.
pub fn value_outside_published_range<E>(
    value: i64,
    (min, max): (i64, i64),
    member: &str,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "Value ({value}) for parameter {member} is invalid. Valid values are from {min} to \
         {max}."
    ))
}

/// `value` if the inclusive published bounds `(min, max)` admit it, or the refusal
/// [`value_outside_published_range`] words for one they do not.
///
/// The one reading of a bounded integer this service has to hold by hand, taken over `i64` so
/// a member published in any narrower integer can be widened into it and answered with its own
/// bounds.
pub fn require_within_published_range<E>(
    value: i64,
    bounds: (i64, i64),
    member: &str,
) -> Result<i64, crate::scaffolded::Scaffolded<E>> {
    let (min, max) = bounds;
    if (min..=max).contains(&value) {
        return Ok(value);
    }
    Err(value_outside_published_range(value, bounds, member))
}

/// How EC2's CORE parameter validator states a parameter the request left out: `The request
/// must contain the parameter <parameter>`.
///
/// The other of the two sentences EC2's `MissingParameter` carries, and the one the surfaces of
/// the original EC2 and VPC objects answer. It names the parameter as the ec2Query WIRE spells
/// it — lowerCamel, the spelling `aws_smithy_schema_server::constraints::path` reports a member
/// under — where [`missing_required_parameter_message`] names the modelled member; the rest is
/// fixed text, so nothing of one run's request is written into the template. The sentence every
/// handler of this crate that resolves an absent parameter itself answers, so the two sides of
/// dispatch cannot word one refusal differently.
pub fn missing_wire_parameter_message(parameter: &str) -> String {
    format!("The request must contain the parameter {parameter}")
}

/// How EC2's request-PARAMETER layer states a value the member that carried it cannot take:
/// `Value (<value>) for parameter <parameter> is invalid`.
///
/// The sentence ENDS there. It states the value the request sent and the member that carried
/// it, and nothing of the rule the value failed — which is what separates it from the same
/// layer's reading of an id that resolves to nothing, whose sentence closes with a period and
/// is built from this one ([`unresolvable_parameter_value`]), and from the clauses that go on
/// to state the rule after it. Both variable parts come from the request, with the echo bounded
/// the way every caller-chosen value this crate quotes back is ([`echoed_resource_id`]), so
/// nothing of one run is written into the template.
///
/// The ONE place that sentence is built, so no two members refused by that layer can word the
/// class differently.
pub fn invalid_value_for_parameter_message(parameter: &str, value: &str) -> String {
    format!(
        "Value ({value}) for parameter {parameter} is invalid",
        value = echoed_resource_id(value),
    )
}

/// Refuse a value the member that carried it cannot take: HTTP 400
/// [`INVALID_PARAMETER_VALUE`] with the sentence [`invalid_value_for_parameter_message`] words.
pub fn invalid_value_for_parameter<E>(
    parameter: &str,
    value: &str,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(invalid_value_for_parameter_message(parameter, value))
}

/// That same clause CLOSED by a period: `Value (<value>) for parameter <parameter> is
/// invalid.`, with nothing after it.
///
/// The reading of that layer's sentence that states no rule — the member and the value the
/// request sent, and then the refusal ends. It is [`invalid_value_for_parameter_message`] with
/// the period, built in ONE place so the closed and the open form cannot drift apart
/// ([`crate::state::unresolvable_parameter_value`] is the refusal that answers the closed form
/// for a value it could not resolve; a value a PUBLISHED RANGE excludes is the other).
pub fn invalid_value_for_parameter_sentence(parameter: &str, value: &str) -> String {
    format!("{}.", invalid_value_for_parameter_message(parameter, value))
}

/// How EC2 states that two members of one request may not be used together: `The parameter
/// '<parameter>' may not be used in combination with '<other>'.`
///
/// Fixed text around the two members, each quoted as the ec2Query WIRE spells it — the
/// spelling the request carried them under — so the caller can map the complaint back to what
/// it sent. Nothing of one run's values is written into it: the members are named, never their
/// contents.
///
/// `parameter` is the member the refusal is ABOUT and `other` the one it may not accompany, in
/// the order EC2's recorded refusal names them.
pub fn parameters_not_combinable_message(parameter: &str, other: &str) -> String {
    format!("The parameter '{parameter}' may not be used in combination with '{other}'.")
}

/// How EC2 states that a member may be used ONLY beside another: `The parameter '<parameter>'
/// may only be used in combination with '<other>'.`
///
/// The dependent half of [`parameters_not_combinable_message`] — the same fixed text around the
/// same two quoted WIRE member names, differing in the one word that says whether the pair must
/// not or must accompany each other. A member whose value only means something as part of
/// asking another resource for something is refused this way, and nothing of one run's values is
/// written into it.
pub fn parameters_only_combinable_message(parameter: &str, other: &str) -> String {
    format!("The parameter '{parameter}' may only be used in combination with '{other}'.")
}

/// How EC2 states that two members naming the SAME thing two ways may not both be given:
/// `<parameter> and <other> can't be used together. Specify only one of these parameters.`
///
/// Fixed text around the two members, each named as the MODEL DECLARES it — this sentence
/// spells them the way the API documents them rather than the way the wire carries them, which
/// is what separates it from [`parameters_not_combinable_message`], the sentence EC2 answers for
/// two members that simply cannot accompany each other. It is the refusal of ALTERNATIVE
/// spellings of one value — a place named by its name and by its id — and it tells the caller
/// what to do about it, so the two halves are symmetric and nothing of one run's values is
/// written into it.
pub fn parameters_not_usable_together_message(parameter: &str, other: &str) -> String {
    format!("{parameter} and {other} can't be used together. Specify only one of these parameters.")
}

/// The member a request names an Availability Zone by NAME under, as the refusal above names
/// it: the member as the model declares it (`CreateVolumeRequest$AvailabilityZone`, and the
/// same member of every other create that places a resource in a zone).
pub const AVAILABILITY_ZONE_MEMBER: &str = "AvailabilityZone";

/// The member a request names that same zone by ID under
/// (`CreateVolumeRequest$AvailabilityZoneId`) — the other half of the pair
/// [`parameters_not_usable_together_message`] is worded for.
pub const AVAILABILITY_ZONE_ID_MEMBER: &str = "AvailabilityZoneId";

/// Refuse a request that named an Availability Zone BOTH by its name and by its id: HTTP 400
/// `InvalidParameterCombination` with [`parameters_not_usable_together_message`] for that pair.
///
/// The ONE place that refusal is worded, so every operation whose input carries both members
/// answers one sentence: the two members are alternative spellings of ONE zone, so a request
/// that gives both has named the place twice and no operation can tell which spelling it meant.
pub fn availability_zone_named_twice<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::invalid_parameter_combination(
        parameters_not_usable_together_message(
            AVAILABILITY_ZONE_MEMBER,
            AVAILABILITY_ZONE_ID_MEMBER,
        ),
    )
}

/// How the surfaces that validate their own input by LISTING what the request left out state a
/// parameter it did not carry: `Missing required parameter in request: <Member>.`
///
/// The third sentence EC2's `MissingParameter` carries, naming the member as the MODEL declares
/// it and closing with a full stop; the rest is fixed text, so nothing of one run's request is
/// written into the template. Which sentence an operation answers is a fact of the API SURFACE
/// it belongs to, recorded by its callers ([`MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES`])
/// exactly as the other two are, and both sides of dispatch answer it from here — the boundary
/// for a member it resolves as absent ([`absent_required_member_message`]) and the handler for
/// one that arrives EMPTY, which is the same mistake.
pub fn missing_required_parameter_in_request_message(member: &str) -> String {
    format!("Missing required parameter in request: {member}.")
}

/// The input shapes whose operation states an absent `@required` member as
/// [`missing_required_parameter_in_request_message`] words it.
///
/// Keyed to the INPUT SHAPE because that is the one key that names the members of ONE operation,
/// so EVERY `@required` member of an operation named here is refused in that operation's own
/// sentence rather than only the member some recording happened to leave out — the same keying
/// [`CORE_PARAMETER_VALIDATOR_INPUT_SHAPES`] uses. An operation not named here keeps its own
/// surface's sentence: the route-table EXPORT, which takes the same required member as the
/// search below, is recorded answering the core validator's sentence instead, so the wording
/// belongs to the operation rather than to the member or to the Transit Gateway surface.
pub const MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES: &[&str] =
    &["SearchTransitGatewayRoutesRequest"];

/// How EC2 refuses a request that carried no filter at all for an operation whose `Filters` is
/// `@required`: `Filters cannot be null or empty`.
///
/// Fixed text with no variable part, and about the member rather than about the request's shape:
/// an operation that SELECTS what it reports with filters can report nothing until it is given
/// one, so a filter list that is absent and one that arrives empty are the same mistake and EC2
/// states both this way. Named here so the boundary refusal and the handler's own check on an
/// empty list answer one sentence.
pub const FILTERS_CANNOT_BE_NULL_OR_EMPTY: &str = "Filters cannot be null or empty";

/// The path the boundary's constraint walk reports an absent `Filters` member under: the
/// member's own name in lowerCamel, which is how `aws_smithy_schema_server::constraints::path`
/// spells a member. Named here so the one place that reads a violation path and the one that
/// words the refusal cannot drift apart.
pub const FILTERS_MEMBER_PATH: &str = "filters";

/// The input shapes whose operation EC2 refuses an absent `@required` member on through its CORE
/// parameter validator, which words the refusal [`missing_wire_parameter_message`].
///
/// EC2 answers `MissingParameter` in two sentences, and WHICH of them an operation answers is a
/// fact of the API SURFACE that operation belongs to, recorded by its callers — exactly as the
/// two sentences for a page size outside a published range are
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]). The surfaces of the original EC2 and VPC objects — the
/// network-interface attachment, the subnet, the security-group reference — are refused by the
/// core parameter validator and answer its sentence; the surfaces added later (IPAM, Client VPN,
/// the Transit Gateway attachments, Capacity Manager) are refused by their own input validation
/// and answer [`missing_required_parameter_message`], which is therefore the default.
///
/// Keyed to the INPUT SHAPE because that is the one key that names the members of ONE operation,
/// so EVERY `@required` member of an operation named here is refused in that operation's own
/// sentence rather than only the member some recording happened to leave out.
pub const CORE_PARAMETER_VALIDATOR_INPUT_SHAPES: &[&str] = &[
    "AttachNetworkInterfaceRequest",
    "DetachNetworkInterfaceRequest",
    "CreateSubnetRequest",
    "DeleteSubnetRequest",
    "DescribeSecurityGroupReferencesRequest",
    // The SECURITY GROUP create is one of those original objects too, and its own handler
    // already answers the core validator's sentence for either of its required members when
    // the request carries the member EMPTY ([`crate::ops::create_security_group`]), so the
    // boundary that resolves the member as ABSENT has to answer the same sentence — one code
    // and one wording whichever side of dispatch found the absence. Read from the recorded
    // failure of an `AWS::EC2::SecurityGroup` declared without a description, whose
    // CloudFormation event quotes this service answering `The request must contain the
    // parameter GroupDescription` (in the behavioral corpus `simparity-behavioral-aws-v1`,
    // check `cloudformation__ec2.cfn-ec2-securitygroup-schema-structure-defers-to-ec2-api-\
    // and-warns`).
    "CreateSecurityGroupRequest",
    // The KEY PAIR import is another of those original objects, and its own handler already
    // answers the core validator's sentence for either of its required members when the
    // request carries the member EMPTY ([`crate::state::validate_key_pair_name`] and
    // [`crate::ops::import_key_pair`]), so the boundary that resolves a member as ABSENT has
    // to answer the same sentence — one code and one wording whichever side of dispatch found
    // the absence.
    "ImportKeyPairRequest",
    // The VPC PEERING CONNECTION is one of those original VPC objects, and the accept names
    // the connection by the one member it takes: a request that carries none of it is refused
    // by the core parameter validator, naming the parameter as the wire spells it. The create
    // beside it already answers that same sentence from inside its own handler for the peer
    // VPC it resolves as absent ([`crate::ops::create_vpc_peering_connection`]), so both sides
    // of this surface word one sentence.
    "AcceptVpcPeeringConnectionRequest",
];

/// The parameter EC2 names the security groups a reference report is asked about by.
///
/// `DescribeSecurityGroupReferencesRequest$GroupId` targets the LIST shape `GroupIds`
/// (`smithy_query(query="operation",operation="DescribeSecurityGroupReferences")`), the member
/// itself keeping the singular name the ec2Query wire indexes its entries under. EC2's refusal
/// names the LIST the service reads the ids into, so the parameter is that shape's name in the
/// lowerCamel the core validator spells a parameter in.
pub const SECURITY_GROUP_IDS_PARAMETER: &str = "groupIds";

/// The parameters EC2 names the description and the name of a security group create by: the
/// names the ec2Query wire carries `CreateSecurityGroupRequest`'s two required members under.
///
/// Named here so the boundary refusal of an ABSENT member and the handler's own refusal of one
/// that arrives EMPTY answer one spelling ([`crate::ops::create_security_group`]).
pub const SECURITY_GROUP_DESCRIPTION_PARAMETER: &str = "GroupDescription";
/// See [`SECURITY_GROUP_DESCRIPTION_PARAMETER`].
pub const SECURITY_GROUP_NAME_PARAMETER: &str = "GroupName";

/// The parameter EC2 names ONE security group by, as the ec2Query wire spells a single-id
/// member — the lowerCamel spelling the core validator reports a member under, where the two
/// above keep the capitalised spelling their own recorded refusal carries.
///
/// Named here so every operation that resolves an absent `GroupId` itself — the group's
/// attribute writers ([`crate::ops::modify_security_group_attribute`],
/// [`crate::ops::reset_security_group_attribute`]) — words that refusal the same way.
pub const SECURITY_GROUP_ID_PARAMETER: &str = "groupId";

/// The parameter EC2 names the ATTRIBUTE an action reads, writes or resets by, as the
/// ec2Query wire spells it — the same name [`unknown_attribute_parameter_value`] quotes the
/// value under, so a request that named no attribute at all and one that named an attribute
/// the action cannot act on both complain about the same parameter.
pub const ATTRIBUTE_PARAMETER: &str = "attribute";

/// The parameter EC2's core validator names for a required member whose own name is not the name
/// it reads the value under: `(input shape, member path, parameter)`.
///
/// One entry per member whose target shape, rather than the member, is what the refusal names
/// ([`SECURITY_GROUP_IDS_PARAMETER`]). A member not named here is reported by the path the
/// constraint walk gives, which is already the wire's own spelling.
pub const RECORDED_WIRE_PARAMETER_SPELLINGS: &[(&str, &str, &str)] = &[
    (
        "DescribeSecurityGroupReferencesRequest",
        "groupId",
        SECURITY_GROUP_IDS_PARAMETER,
    ),
    // The security group create's two required members are read under the names the ec2Query
    // wire carries them: `CreateSecurityGroupRequest$Description` has the `@xmlName`
    // `GroupDescription` (`smithy_query(query="operation",operation="CreateSecurityGroup")`),
    // and `$GroupName` declares none, so the wire carries the member's own name. Those are the
    // parameters EC2's validator names — the description's being the spelling the recorded
    // CloudFormation failure of a group declared without it quotes — and the same two this
    // operation's handler names for a member that arrives empty.
    (
        "CreateSecurityGroupRequest",
        "description",
        SECURITY_GROUP_DESCRIPTION_PARAMETER,
    ),
    (
        "CreateSecurityGroupRequest",
        "groupName",
        SECURITY_GROUP_NAME_PARAMETER,
    ),
    // The key pair import reads both of its required members under the names the ec2Query wire
    // carries them: `ImportKeyPairRequest$KeyName` and `$PublicKeyMaterial` each declare that
    // `ec2QueryName` (`smithy_query(query="operation",operation="ImportKeyPair")`), which is
    // the spelling EC2's validator names, and the same two this operation's handler names for a
    // member that arrives empty.
    ("ImportKeyPairRequest", "keyName", KEY_PAIR_NAME_WIRE_PARAMETER),
    (
        "ImportKeyPairRequest",
        "publicKeyMaterial",
        PUBLIC_KEY_MATERIAL_PARAMETER,
    ),
];

/// The parameter EC2's core validator names a key pair's NAME by where it refuses the import
/// for leaving it out: the `ec2QueryName` the model declares on `ImportKeyPairRequest$KeyName`,
/// which is the member's own name rather than the lowerCamel the constraint walk reports a path
/// in.
///
/// Named here so the boundary refusal of an ABSENT name and the handler's own refusal of one
/// that arrives EMPTY answer one spelling ([`crate::state::validate_key_pair_name`]).
pub const KEY_PAIR_NAME_WIRE_PARAMETER: &str = "KeyName";

/// The parameter EC2's core validator names the imported PUBLIC KEY by, from the same
/// `ec2QueryName` on `ImportKeyPairRequest$PublicKeyMaterial` — see
/// [`KEY_PAIR_NAME_WIRE_PARAMETER`].
pub const PUBLIC_KEY_MATERIAL_PARAMETER: &str = "PublicKeyMaterial";

/// The parameter EC2's core validator names the member at `path` of `input_shape` by: the path
/// the constraint walk reports, unless that member's recorded spelling differs
/// ([`RECORDED_WIRE_PARAMETER_SPELLINGS`]).
pub fn wire_parameter_name(input_shape: Option<&str>, path: &str) -> String {
    RECORDED_WIRE_PARAMETER_SPELLINGS
        .iter()
        .find(|(shape, member, _)| Some(*shape) == input_shape && *member == path)
        .map_or_else(
            || path.to_string(),
            |(_, _, parameter)| (*parameter).to_string(),
        )
}

/// The wire parameter GROUP EC2 names a member under where the whole refusal is that name:
/// `(input shape, member path, parameter group)`.
///
/// EC2's query validator refuses some absent members by stating the parameter group it reads
/// the value under and NOTHING else — no sentence around it — which is the third of the three
/// answers [`absent_required_member_message`] gives. The group is not a spelling of the
/// member: `ModifyReservedInstancesRequest$TargetConfigurations` is read under the
/// `TargetReservedInstancesConfigurationSet` group, where the model declares the member's
/// `xmlName` as the list's ITEM type
/// (`smithy_query(query="operation",operation="ModifyReservedInstances")`), so the group a
/// member belongs to is recorded here rather than derived.
///
/// Keyed on `(input shape, member path)` — the one key that names a member of ONE operation —
/// because both the group's name and the fact that this surface states it alone are facts of
/// that operation recorded by its callers, exactly as the page-size wordings are
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]). A member not named here keeps the sentence its surface
/// words, so nothing is answered with a group name this service has not recorded.
pub const RECORDED_PARAMETER_GROUP_ONLY_REFUSALS: &[(&str, &str, &str)] = &[(
    "ModifyReservedInstancesRequest",
    "targetConfigurations",
    "TargetReservedInstancesConfigurationSet",
)];

/// The parameter group EC2 answers as the WHOLE message for the absent member at `path` of
/// `input_shape`, or `None` when that member's refusal is a sentence
/// ([`RECORDED_PARAMETER_GROUP_ONLY_REFUSALS`]).
pub fn parameter_group_only_refusal(input_shape: Option<&str>, path: &str) -> Option<&'static str> {
    RECORDED_PARAMETER_GROUP_ONLY_REFUSALS
        .iter()
        .find(|(shape, member, _)| Some(*shape) == input_shape && *member == path)
        .map(|(_, _, parameter)| *parameter)
}

/// The sentence EC2 refuses a request that left out the `@required` member at `path` of
/// `input_shape` with, under the one code it answers that refusal with
/// ([`MISSING_PARAMETER`]).
///
/// Five answers, read off the member and the surface rather than off the request:
///
/// * a required FILTER LIST is [`FILTERS_CANNOT_BE_NULL_OR_EMPTY`], the sentence EC2 states
///   that member's own non-empty rule in, whichever operation carries it;
/// * a member whose refusal EC2 states as the WIRE PARAMETER GROUP ALONE
///   ([`RECORDED_PARAMETER_GROUP_ONLY_REFUSALS`]) is that group's name and nothing else, with
///   no sentence around it;
/// * an operation of a surface the core parameter validator refuses
///   ([`CORE_PARAMETER_VALIDATOR_INPUT_SHAPES`]) answers
///   [`missing_wire_parameter_message`], naming the parameter as the wire spells it;
/// * an operation whose surface LISTS what the request left out
///   ([`MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES`]) answers
///   [`missing_required_parameter_in_request_message`];
/// * every other operation answers [`missing_required_parameter_message`], naming the member as
///   the model declares it.
///
/// `input_shape` is the input being read; `None` — a refusal given before any input shape was
/// read — takes the default, never another request's surface.
pub fn absent_required_member_message(input_shape: Option<&str>, path: &str) -> String {
    if path == FILTERS_MEMBER_PATH {
        return FILTERS_CANNOT_BE_NULL_OR_EMPTY.to_string();
    }
    if let Some(parameter) = parameter_group_only_refusal(input_shape, path) {
        return parameter.to_string();
    }
    if input_shape.is_some_and(|shape| CORE_PARAMETER_VALIDATOR_INPUT_SHAPES.contains(&shape)) {
        return missing_wire_parameter_message(&wire_parameter_name(input_shape, path));
    }
    if input_shape
        .is_some_and(|shape| MISSING_REQUIRED_PARAMETER_IN_REQUEST_INPUT_SHAPES.contains(&shape))
    {
        return missing_required_parameter_in_request_message(&declared_member_name(path));
    }
    missing_required_parameter_message(&declared_member_name(path))
}

/// The SENTENCE one API surface of EC2 words a page size outside its published range with.
///
/// One refusal class, several wordings: the surfaces of the original EC2 and VPC objects state
/// the value, the parameter and the bound, where the surfaces added later state the limit or the
/// whole published range. Each variant interpolates only the value the REQUEST sent and the
/// bound the member's own `@range` publishes, so an operation whose range differs is refused
/// with its own numbers; the variants that state the whole range carry it, because the
/// constraint walk reports only the bound that was missed.
#[derive(Debug, Clone, Copy)]
pub enum PageSizeWording {
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value smaller
    /// <clause> <bound>.` — the sentence EC2's core parameter validator words, which names the
    /// member the way that surface spells it and either admits the bound or excludes it.
    ValueForParameter {
        /// How this surface spells the member: `maxResults` on the wire, or `MaxResults` as the
        /// model declares it.
        parameter: &'static str,
        /// `than` where the sentence excludes the bound, `than or equal to` where it admits it.
        clause: &'static str,
    },
    /// [`PageSizeWording::ValueForParameter`]'s sentence with the value written in UNSPACED
    /// parentheses and the comparison worded `less` rather than `smaller` — `Value (<value>) for
    /// parameter <parameter> is invalid. Expecting a value greater <clause> <bound>.` The spacing
    /// and the comparison word are facts of the surface recorded by its caller, exactly as the
    /// clause is ([`PageSizeWording::ValueForParameterLess`] is the spaced form of the same
    /// comparison), so every form comes out of the one template
    /// ([`value_for_parameter_message`]) rather than sentences that could drift apart.
    ValueForParameterUnspaced {
        /// How this surface spells the member.
        parameter: &'static str,
        /// `than` where the sentence excludes the bound, `than or equal to` where it admits it.
        clause: &'static str,
    },
    /// `Value (<value>) for parameter <parameter> is invalid. Parameter must be less than or
    /// equal to <bound>.` — the sentence that names the value and the member and then states the
    /// bound as a rule the PARAMETER is held to, admitting the bound itself, with the comparison
    /// worded `less`/`greater` ([`PageSizeBound::lesser_comparison`]).
    ValueThenParameterAgainstBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `The value <value> for the <parameter> parameter must be between <minimum> and <maximum>.
    /// Change the value and try again.` — the sentence that states the value the request asked
    /// for, the whole window of page sizes the read serves and what the caller is to do about it.
    ValueWithinWindowToRetry {
        /// How this surface spells the member.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// One sentence BELOW the smallest page a surface serves and another ABOVE the largest.
    ///
    /// The two bounds of one range are two refusals, and a surface whose caller recorded a
    /// different sentence for each states each one — where
    /// [`PageSizeWording::recorded_below_smallest_only`] and its ceiling counterpart cover the
    /// surfaces recorded on ONE bound, which keep the service's default sentence on the other.
    PerBound {
        /// The sentence a page size below the smallest page the surface serves is refused with.
        below_smallest: &'static PageSizeWording,
        /// The sentence a page size above the largest page it serves is refused with.
        above_largest: &'static PageSizeWording,
    },
    /// `The requested max results (<value>) is larger than limit (<bound>).` — the sentence
    /// that states the limit the request overshot rather than the member that carried it.
    AgainstLimit,
    /// `MaxResults must be between <minimum> and <maximum>` — the sentence that states the whole
    /// published range, whichever end the value fell outside.
    WithinRange {
        /// The `(minimum, maximum)` of the member's own `@range`
        /// (`smithy_query(query="operation", …)` reports it on `MaxResults`).
        published: (i32, i32),
    },
    /// `The MaxResults parameter cannot be larger than <bound>.` — the sentence that names
    /// the member and states the bound as a limit the parameter may not pass, rather than
    /// stating the value the request sent.
    ParameterAgainstBound,
    /// `The number of requested max results must be between <minimum> and <maximum>.` — the
    /// same rule stated of the COUNT of results, which is how the IPAM surface words it.
    CountWithinRange {
        /// The `(minimum, maximum)` this sentence states, as AWS states them for that surface.
        published: (i32, i32),
    },
    /// `MaxResults must be greater than <bound>.` — the sentence that names the member and the
    /// one bound that was missed.
    ComparedWithBound,
    /// `Value (<value>) for parameter <parameter> is invalid. ` — the PARAMETER layer's own
    /// clause, which names the member and the value and states no reason after the separating
    /// space, exactly as that layer refuses a filter name
    /// ([`invalid_filter_parameter_value`]).
    ParameterLayer {
        /// The member as that layer names it.
        parameter: &'static str,
    },
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value from (
    /// <minimum> ) to  ( <maximum> ).` — the sentence that states the WHOLE permitted
    /// interval, whichever end the value fell outside, rather than only the bound it missed.
    ///
    /// The spacing is AWS's own: one space inside each group, and TWO before the group
    /// carrying the maximum.
    WithinInterval {
        /// How this surface spells the member.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states
        /// in full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `Invalid value for parameter <parameter>, value: <value>, valid min value: <bound>` —
    /// the sentence that names the parameter, the value the request sent and the smallest page
    /// it may ask for, and ends without a stop. Recorded for the FLOOR alone
    /// ([`PageSizeWording::recorded_below_smallest_only`]).
    AgainstValidBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `The <parameter> isn't valid.` — the sentence that names the member and nothing of the
    /// request at all, this surface's whole answer for a page size it will not serve. Recorded
    /// for the FLOOR alone ([`PageSizeWording::recorded_below_smallest_only`]).
    ParameterNotValid {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Expected to be provided a positive <parameter> parameter.` — the sentence that states
    /// the rule the page size broke rather than the value or the bound. Recorded for the FLOOR
    /// alone ([`PageSizeWording::recorded_below_smallest_only`]).
    PositiveParameter {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `The specified <parameter> value isn't valid. The value must be <bound> or greater.` —
    /// the sentence that names the member and the smallest page the operation serves, and
    /// nothing of the request. Recorded for the FLOOR alone
    /// ([`PageSizeWording::recorded_below_smallest_only`]).
    SpecifiedValueAgainstBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value greater than
    /// <bound - 1>` — the core validator's sentence with the bound EXCLUDED by naming its
    /// neighbour (the largest page size the operation refuses) and no stop at the end.
    /// Recorded for the FLOOR alone ([`PageSizeWording::recorded_below_smallest_only`]).
    ValueForParameterPastBound {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Value ( <value> ) for parameter <parameter> is invalid. Expecting a value less than or
    /// equal to <bound>.` — the core validator's sentence with the comparison worded `less`
    /// where [`PageSizeWording::ValueForParameter`] words it `smaller`. The two differ in that
    /// ONE word, which is a fact of the surface recorded answering it and not of the bound.
    ValueForParameterLess {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Value (<value>) for parameter <parameter> is invalid. Parameter must be a positive
    /// integer.` — the sentence that states the RULE a page size of none or fewer broke, with
    /// the value in UNSPACED parentheses, rather than the bound it missed. Recorded for the
    /// FLOOR alone ([`PageSizeWording::recorded_below_smallest_only`]).
    ParameterMustBePositive {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `The specified maximum results (<value>) must be greater than <floor> and less than or
    /// equal to <ceiling>.` — the sentence that states the whole WINDOW of page sizes the read
    /// serves, with the floor stated EXCLUSIVELY and the ceiling inclusively, whichever end the
    /// value fell outside.
    SpecifiedMaximumResultsWithinWindow {
        /// The `(exclusive floor, inclusive ceiling)` this sentence states, as AWS states them
        /// for that surface.
        stated: (i32, i32),
    },
    /// `MaxResults may not be more than <bound>.` — the sentence that names the member and the
    /// largest page the surface serves, and nothing of the request at all. Recorded for the
    /// CEILING alone ([`PageSizeWording::recorded_above_largest_only`]).
    ParameterNotMoreThanBound,
    /// `Invalid value '<value>' for parameter <parameter>. <parameter> must be between
    /// <minimum> and <maximum>.` — the sentence that quotes the value the request sent and then
    /// states the whole window of page sizes the read serves, naming the member twice. It states
    /// BOTH bounds, so it is the surface's answer whichever end the value fell outside.
    InvalidValueWithinRange {
        /// How this surface spells the member.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `The value of <parameter> exceeds the maximum of <bound>.` — the sentence that names the
    /// member and the largest page the read serves, and states the relation rather than the
    /// value the request sent. Recorded for the CEILING alone
    /// ([`PageSizeWording::recorded_above_largest_only`]).
    ValueExceedsMaximum {
        /// How this surface spells the member.
        parameter: &'static str,
    },
    /// `Value (<value>) for parameter <parameter> is invalid. Value must be between [<minimum>,
    /// <maximum>].` — the sentence that states the value in UNSPACED parentheses and then the
    /// whole legal interval, whichever end the value fell outside.
    ValueWithinStatedInterval {
        /// How this surface spells the member.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `The maximum number of results per page must be in the range [<minimum>:<maximum>].` —
    /// the sentence that states the whole published range of PAGE SIZES and nothing of the
    /// request, with each bound written in the digit grouping AWS prints it in
    /// ([`grouped_thousands`]).
    ResultsPerPageWithinRange {
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `The requested max results <value> must be between <minimum> and <maximum>.` — the
    /// sentence that states the value the request asked for, UNPARENTHESISED, and then the whole
    /// window of page sizes the read serves, whichever end the value fell outside.
    RequestedMaxResultsWithinRange {
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `The requested max results (<value>) is larger than limit (<limit>).` —
    /// [`PageSizeWording::AgainstLimit`] with the limit it states carried rather than read off
    /// the bound the walk reported, and the relation worded as that surface words it on EITHER
    /// bound: the limit this sentence names is the one the service behind the read holds a page
    /// size to, which is not the maximum the member's own `@range` publishes.
    AgainstStatedLimit {
        /// The limit this surface states, as AWS states it for that read.
        limit: i32,
    },
    /// `MaxResults should be in the range of <minimum> to <maximum>` — the sentence that names
    /// the member as the model declares it and states the whole published range as a range,
    /// with no stop at the end and nothing of the request in it.
    ShouldBeInRange {
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// AWS's own validation clause for the value, inside its envelope — `1 validation error
    /// detected: Value '<value>' at '<parameter>' failed to satisfy constraint: Member must have
    /// value greater than or equal to <bound>` — which is what the surfaces refusing a page size
    /// at the MODEL layer answer, naming the member as that layer names it rather than as the
    /// wire spells it.
    ValidationClause {
        /// The member that layer names, which is the name AWS's clause states.
        parameter: &'static str,
    },
    /// `The value for '<parameter>' is not valid. Specify a value between <minimum> and
    /// <maximum>.<value>` — the sentence that names the parameter in the form the CLI spells it,
    /// states the whole window of page sizes the read serves and then the value the request
    /// asked for.
    ValueNotValidWithinRange {
        /// The parameter as this surface names it, which is its CLI spelling.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `The value for '<parameter>' is not valid. Specify a value between <minimum> and
    /// <maximum>.` — [`PageSizeWording::ValueNotValidWithinRange`] without the value the request
    /// asked for after it: the sentence names the parameter in the form the CLI spells it and
    /// states the whole window of page sizes the read serves, and echoes no part of the request.
    /// It states BOTH bounds, so it is the surface's answer whichever end the value fell outside.
    SpecifyValueWithinRange {
        /// The parameter as this surface names it, which is its CLI spelling.
        parameter: &'static str,
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
    /// `Maximum results allowed are between <minimum> and <maximum>` — the sentence that states
    /// the whole range of page sizes the read allows and nothing of the request at all, with no
    /// stop at the end. It states BOTH bounds, so it is the surface's answer whichever end the
    /// value fell outside, and it is the sentence this crate already words for a page size
    /// outside a published range ([`max_results_allowed_between_message`]).
    MaximumResultsAllowedWithinRange {
        /// The `(minimum, maximum)` of the member's own `@range`, which the sentence states in
        /// full where the constraint walk reports only the bound that was missed.
        published: (i32, i32),
    },
}

impl PageSizeWording {
    /// Whether this sentence is one recorded for the FLOOR of a published range alone — the
    /// words a surface refuses a page size BELOW the smallest page it serves with, which say
    /// nothing about a page size above its ceiling.
    ///
    /// A surface recorded on one bound only keeps, on the other, the code and the sentence
    /// every paged operation whose own wording is not recorded answers
    /// ([`DEFAULT_PAGE_SIZE_WORDING`]) rather than a ceiling sentence this service has not
    /// recorded: "must be 1 or greater" is no answer for a page size of 2000.
    fn recorded_below_smallest_only(self) -> bool {
        matches!(
            self,
            Self::AgainstValidBound { .. }
                | Self::ParameterNotValid { .. }
                | Self::PositiveParameter { .. }
                | Self::SpecifiedValueAgainstBound { .. }
                | Self::ValueForParameterPastBound { .. }
                | Self::ParameterMustBePositive { .. }
        )
    }

    /// Whether this sentence is one recorded for the CEILING of a published range alone — the
    /// words a surface refuses a page size ABOVE the largest page it serves with, which say
    /// nothing about a page size below its floor.
    ///
    /// The other end of [`PageSizeWording::recorded_below_smallest_only`], on its terms: a
    /// surface recorded on one bound only keeps, on the other, the code and the sentence every
    /// paged operation whose own wording is not recorded answers
    /// ([`DEFAULT_PAGE_SIZE_WORDING`]) rather than a floor sentence this service has not
    /// recorded.
    fn recorded_above_largest_only(self) -> bool {
        matches!(
            self,
            Self::ParameterNotMoreThanBound | Self::ValueExceedsMaximum { .. }
        )
    }

    /// This surface's sentence for `value`, refused against `bound` — the bound the constraint
    /// walk reports — on the `outside` end of the published range.
    pub fn message(self, value: &str, bound: &str, outside: PageSizeBound) -> String {
        let recorded_on_other_bound_only = match outside {
            PageSizeBound::Largest => self.recorded_below_smallest_only(),
            PageSizeBound::Smallest => self.recorded_above_largest_only(),
        };
        if recorded_on_other_bound_only {
            return DEFAULT_PAGE_SIZE_SENTENCE.message(value, bound, outside);
        }
        match self {
            Self::ValueForParameter { parameter, clause } => {
                page_size_message(parameter, clause, value, bound, outside)
            }
            Self::ValueForParameterUnspaced { parameter, clause } => value_for_parameter_message(
                parameter,
                ValueSpacing::Unspaced,
                outside.lesser_comparison(),
                clause,
                value,
                bound,
            ),
            Self::ValueThenParameterAgainstBound { parameter } => format!(
                "Value ({value}) for parameter {parameter} is invalid. Parameter must be \
                 {comparison} than or equal to {bound}.",
                comparison = outside.lesser_comparison(),
            ),
            Self::ValueWithinWindowToRetry {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "The value {value} for the {parameter} parameter must be between {minimum} and \
                 {maximum}. Change the value and try again."
            ),
            Self::PerBound {
                below_smallest,
                above_largest,
            } => match outside {
                PageSizeBound::Smallest => below_smallest.message(value, bound, outside),
                PageSizeBound::Largest => above_largest.message(value, bound, outside),
            },
            Self::AgainstLimit => format!(
                "The requested max results ({value}) is {relation} than limit ({bound}).",
                relation = outside.relation(),
            ),
            Self::WithinRange {
                published: (minimum, maximum),
            } => format!("MaxResults must be between {minimum} and {maximum}"),
            Self::ParameterAgainstBound => format!(
                "The MaxResults parameter cannot be {relation} than {bound}.",
                relation = outside.relation(),
            ),
            Self::CountWithinRange {
                published: (minimum, maximum),
            } => format!(
                "The number of requested max results must be between {minimum} and {maximum}."
            ),
            Self::ComparedWithBound => format!(
                "MaxResults must be {comparison} than {bound}.",
                comparison = outside.comparison(),
            ),
            Self::ParameterLayer { parameter } => {
                format!("Value ({value}) for parameter {parameter} is invalid. ")
            }
            Self::WithinInterval {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "Value ( {value} ) for parameter {parameter} is invalid. \
                 Expecting a value from ( {minimum} ) to  ( {maximum} )."
            ),
            Self::AgainstValidBound { parameter } => format!(
                "Invalid value for parameter {parameter}, value: {value}, valid min value: \
                 {bound}"
            ),
            Self::ParameterNotValid { parameter } => format!("The {parameter} isn't valid."),
            Self::PositiveParameter { parameter } => {
                format!("Expected to be provided a positive {parameter} parameter.")
            }
            Self::SpecifiedValueAgainstBound { parameter } => format!(
                "The specified {parameter} value isn't valid. The value must be {bound} or \
                 greater."
            ),
            Self::ValueForParameterPastBound { parameter } => format!(
                "Value ( {value} ) for parameter {parameter} is invalid. Expecting a value \
                 greater than {refused}",
                refused = largest_refused_page_size(bound),
            ),
            Self::ValueForParameterLess { parameter } => page_size_message_compared(
                parameter,
                outside.lesser_comparison(),
                DEFAULT_PAGE_SIZE_WORDING.1,
                value,
                bound,
            ),
            Self::ParameterMustBePositive { parameter } => format!(
                "Value ({value}) for parameter {parameter} is invalid. Parameter must be a \
                 positive integer."
            ),
            Self::SpecifiedMaximumResultsWithinWindow {
                stated: (floor, ceiling),
            } => format!(
                "The specified maximum results ({value}) must be greater than {floor} and less \
                 than or equal to {ceiling}."
            ),
            Self::ParameterNotMoreThanBound => {
                format!("MaxResults may not be more than {bound}.")
            }
            Self::InvalidValueWithinRange {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "Invalid value '{value}' for parameter {parameter}. {parameter} must be between \
                 {minimum} and {maximum}."
            ),
            Self::ValueExceedsMaximum { parameter } => {
                format!("The value of {parameter} exceeds the maximum of {bound}.")
            }
            Self::ValueWithinStatedInterval {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "Value ({value}) for parameter {parameter} is invalid. Value must be between \
                 [{minimum}, {maximum}]."
            ),
            Self::ResultsPerPageWithinRange {
                published: (minimum, maximum),
            } => format!(
                "The maximum number of results per page must be in the range [{minimum}:{maximum}].",
                minimum = grouped_thousands(minimum),
                maximum = grouped_thousands(maximum),
            ),
            Self::RequestedMaxResultsWithinRange {
                published: (minimum, maximum),
            } => format!(
                "The requested max results {value} must be between {minimum} and {maximum}."
            ),
            Self::AgainstStatedLimit { limit } => format!(
                "The requested max results ({value}) is larger than limit ({limit})."
            ),
            Self::ShouldBeInRange {
                published: (minimum, maximum),
            } => format!("MaxResults should be in the range of {minimum} to {maximum}"),
            Self::ValidationClause { parameter } => {
                validation_clause(parameter, value, bound, outside)
            }
            Self::ValueNotValidWithinRange {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "The value for '{parameter}' is not valid. Specify a value between {minimum} and \
                 {maximum}.{value}"
            ),
            Self::SpecifyValueWithinRange {
                parameter,
                published: (minimum, maximum),
            } => format!(
                "The value for '{parameter}' is not valid. Specify a value between {minimum} and \
                 {maximum}."
            ),
            Self::MaximumResultsAllowedWithinRange {
                published: (minimum, maximum),
            } => max_results_allowed_between_message(minimum, maximum),
        }
    }
}

/// AWS's own validation clause for a page size outside the range a member publishes, inside the
/// envelope AWS states it in ([`PageSizeWording::ValidationClause`]).
///
/// The clause itself is the FRAMEWORK's — the one
/// `aws_smithy_schema_server::envelope` builds from a violation — so the surfaces that answer it
/// cannot word it a second way; only the member it names is this surface's, because AWS's model
/// layer names the page size of such a read by the name that layer gives it rather than by the
/// member the wire carries. The bound and the value are the ones the walk reported, so an
/// operation whose published range differs states its own.
fn validation_clause(
    parameter: &str,
    value: &str,
    bound: &str,
    outside: PageSizeBound,
) -> String {
    let kind = match outside {
        PageSizeBound::Smallest => {
            ::aws_smithy_schema_server::ViolationKind::MinValue(bound.to_string())
        }
        PageSizeBound::Largest => {
            ::aws_smithy_schema_server::ViolationKind::MaxValue(bound.to_string())
        }
    };
    ::aws_smithy_schema_server::envelope(&[::aws_smithy_schema_server::Violation {
        path: parameter.to_string(),
        kind,
        // Already elided by the constraint walk that reported it, so echoing it cannot amplify a
        // request into an arbitrarily long response.
        value: Some(value.to_string()),
        sensitive: false,
    }])
    .unwrap_or_default()
}

/// `value` with the thousands separator AWS writes a page-size bound with in the sentence that
/// states the whole range of page sizes a read serves
/// ([`PageSizeWording::ResultsPerPageWithinRange`]): the digits grouped in threes from the
/// right, each group after the first preceded by a comma.
///
/// Derived from the bound itself, so a surface publishing another range states its own numbers
/// in the same grouping rather than a copied string.
fn grouped_thousands(value: i32) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    if value.is_negative() {
        grouped.push('-');
    }
    for (position, digit) in digits.char_indices() {
        if position > 0 && (digits.len() - position).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// The largest page size a surface whose floor sentence EXCLUDES its bound names in that
/// sentence: the value just below `bound`, the smallest page the operation serves
/// ([`PageSizeWording::ValueForParameterPastBound`]).
///
/// Derived from the bound the constraint walk reports — the member's own `@range` minimum — so
/// an operation publishing another floor states its own neighbour rather than a copied number.
/// A bound that is no integer is stated as the walk reported it, which cannot happen for a
/// `@range` the model declares.
fn largest_refused_page_size(bound: &str) -> String {
    bound.trim().parse::<i64>().map_or_else(
        |_| bound.to_string(),
        |smallest_served| smallest_served.saturating_sub(1).to_string(),
    )
}

/// How EC2's own refusal of a page size OUTSIDE the range ONE operation publishes reads, for
/// the operations whose refusal its callers recorded.
///
/// One refusal class, several recorded answers. `DescribeSubnets` names the member as the model
/// declares it and admits the bound itself ("smaller than or equal to 1000"), while
/// `DescribeSecurityGroups` names it in lowerCamel and excludes it ("smaller than 1000"), the
/// surfaces added later state the limit or the whole published range instead, and the code
/// differs per operation and per BOUND: the paged describes whose refusal was recorded
/// elsewhere answer EC2's own [`INVALID_MAX_RESULTS`]. WHICH an operation answers is a fact of
/// that operation recorded by its caller and not of the bound, exactly as the two sentences for
/// a page size below the minimum differ ([`max_results_below_bound_message`]) — so it is keyed
/// to the INPUT SHAPE being read, the one key that names a member of one operation.
#[derive(Debug, Clone, Copy)]
pub struct RecordedPageSizeRefusal {
    /// The input shape whose request this reads the refusal for, as the model names it.
    pub input_shape: &'static str,
    /// The code EC2 answers a page size BELOW the smallest page this operation serves with.
    pub below_smallest_code: &'static str,
    /// The code EC2 answers a page size ABOVE the largest page it serves with.
    pub above_largest_code: &'static str,
    /// The sentence this operation's surface words that refusal with, on both bounds of its
    /// published range — unless it is one recorded for the FLOOR alone
    /// ([`PageSizeWording::recorded_below_smallest_only`]), where a page size above the ceiling
    /// keeps the sentence every paged operation whose own wording is not recorded answers.
    pub wording: PageSizeWording,
}

/// The recorded refusals themselves, one per operation.
///
/// An operation NOT named here keeps the code and the sentence every other paged operation
/// answers: [`INVALID_MAX_RESULTS`] with [`DEFAULT_PAGE_SIZE_WORDING`] for a page size it will
/// not page with, either side of its published range.
pub const RECORDED_PAGE_SIZE_WORDINGS: &[RecordedPageSizeRefusal] = &[
    RecordedPageSizeRefusal {
        input_shape: "DescribeSecurityGroupsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "maxResults",
            clause: "than",
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeSubnetsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeVpcsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    // `DescribeNetworkInterfaces` publishes `DescribeNetworkInterfacesMaxResults`, `@range`
    // 5..1000 (`smithy_query(query="operation",operation="DescribeNetworkInterfaces")`), and
    // its recorded refusals name the member as the MODEL declares it and admit the bound
    // itself, on EITHER side of that range, under the code EC2 answers for a parameter
    // carrying a value it cannot use — the same pair the VPC describe beside it was recorded
    // with, rather than this service's own page-size code on the floor.
    RecordedPageSizeRefusal {
        input_shape: "DescribeNetworkInterfacesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    // The route table describe is recorded answering the code EC2 gives for a parameter value
    // it cannot use rather than its own page-size code, in the sentence that names the member as
    // the model declares it (`DescribeRouteTablesMaxResults`, `@range` 5..100, so the bound it
    // states is its own) — the same pair the VPC describe beside it answers.
    RecordedPageSizeRefusal {
        input_shape: "DescribeRouteTablesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than or equal to",
        },
    },
    // The security group RULE describe is recorded answering that same code over the sentence
    // every paged operation whose own wording is not recorded answers
    // ([`DEFAULT_PAGE_SIZE_WORDING`], which spells the member in lowerCamel): the code is this
    // operation's own fact, the wording is the service's default.
    RecordedPageSizeRefusal {
        input_shape: "DescribeSecurityGroupRulesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
    // `DescribeTransitGatewayRouteTables` publishes a maximum of 1000 (`MaxResults`
    // `@range` 5..1000) and is refused by the PARAMETER layer, which states no reason after
    // the separating space and names the member as the model declares it; a page size past
    // the ceiling carries the code EC2 uses for a parameter value it cannot use.
    RecordedPageSizeRefusal {
        input_shape: "DescribeTransitGatewayRouteTablesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ParameterLayer {
            parameter: "MaxResults",
        },
    },
    // The managed prefix list describe states the limit the request overshot.
    RecordedPageSizeRefusal {
        input_shape: "DescribeManagedPrefixListsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::AgainstLimit,
    },
    // The BYOIP CIDR describe states the bound its `MaxResults` may not pass
    // (`DescribeByoipCidrsMaxResults`, `@range` 1..100), naming the member as the model
    // declares it and the value not at all, under EC2's own [`INVALID_MAX_RESULTS`].
    RecordedPageSizeRefusal {
        input_shape: "DescribeByoipCidrsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ParameterAgainstBound,
    },
    // The Reachability Analyzer describes state the whole range their `MaxResults`
    // publishes (`NetworkInsightsMaxResults`, `@range` 1..100).
    RecordedPageSizeRefusal {
        input_shape: "DescribeNetworkInsightsPathsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::WithinRange {
            published: NETWORK_INSIGHTS_PAGE_SIZE_RANGE,
        },
    },
    // The IPAM discovery reads state the same rule of the COUNT of results, with the bounds
    // AWS states in that sentence.
    RecordedPageSizeRefusal {
        input_shape: "GetIpamDiscoveredAccountsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::CountWithinRange {
            published: IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE,
        },
    },
    // The per-pool IPAM allocation read states that same rule of the COUNT of results, with
    // the bounds its own `MaxResults` publishes.
    RecordedPageSizeRefusal {
        input_shape: "GetIpamPoolAllocationsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::CountWithinRange {
            published: IPAM_POOL_ALLOCATION_PAGE_SIZE_RANGE,
        },
    },
    // `GetVpnConnectionDeviceTypes` names the member and the one bound that was missed
    // (`GVCDMaxResults`, `@range` 200..1000).
    RecordedPageSizeRefusal {
        input_shape: "GetVpnConnectionDeviceTypesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ComparedWithBound,
    },
    // `GetManagedPrefixListAssociations` publishes 5..255
    // (`GetManagedPrefixListAssociationsMaxResults`), and a page size below that floor is
    // recorded carrying the code EC2 answers for a parameter value it cannot use rather than
    // its own page-size code: EC2 is not uniform here, so this operation's floor refusal is
    // keyed to it instead of taking the default. Its sentence is the one every paged operation
    // whose own wording is not recorded answers ([`DEFAULT_PAGE_SIZE_WORDING`]).
    RecordedPageSizeRefusal {
        input_shape: "GetManagedPrefixListAssociationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
    // The reads OF THE INSTANCE-TYPE CATALOG state the whole permitted interval, whichever end
    // the value fell outside, each with the bounds its OWN member publishes: `DITOMaxResults`
    // carries `@range` 5..1000 and `DITMaxResults` 5..100
    // (`smithy_query(query="operation",operation="DescribeInstanceTypeOfferings")` and
    // `…="DescribeInstanceTypes"`), so neither states the other's numbers.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceTypeOfferingsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::WithinInterval {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            published: INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE,
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceTypesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::WithinInterval {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            published: INSTANCE_TYPES_PAGE_SIZE_RANGE,
        },
    },
    // The declarative-policies report read names the parameter, the value and the smallest page
    // it serves, under EC2's own page-size code
    // (`smithy_query(query="operation",operation="DescribeDeclarativePoliciesReports")` reports
    // `DeclarativePoliciesMaxResults`, `@range` 1..1000, so the bound it states is its own).
    RecordedPageSizeRefusal {
        input_shape: "DescribeDeclarativePoliciesReportsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::AgainstValidBound {
            parameter: "MaxResults",
        },
    },
    // The application-status check ASSOCIATION read quotes the value and states the whole window
    // of page sizes it serves, under the code EC2 answers for a parameter value it cannot use
    // (`smithy_query(query="operation",operation="DescribeApplicationStatusCheckAssociations")`
    // reports `DescribeApplicationStatusCheckAssociationsMaxResults`, `@range` 5..1000, so the
    // bounds the sentence states are its own). The sentence names both bounds, so it is this
    // surface's answer on either one.
    RecordedPageSizeRefusal {
        input_shape: "DescribeApplicationStatusCheckAssociationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::InvalidValueWithinRange {
            parameter: "MaxResults",
            published: APPLICATION_STATUS_CHECK_ASSOCIATIONS_PAGE_SIZE_RANGE,
        },
    },
    // The aggregated application-status read states the member in the lowerCamel the wire spells
    // it and the largest page it serves, under the parameter-value code
    // (`smithy_query(query="operation",operation="DescribeApplicationStatus")` reports
    // `DescribeApplicationStatusMaxResults`, `@range` 1..100, so the bound it states is its own).
    // Only that sentence is recorded, so a page size below the floor keeps the sentence every
    // read whose own floor wording is not recorded answers — under THIS read's own code, because
    // one validator answers a page size it will not page with at either end of the window and its
    // code is not this service's page-size one.
    RecordedPageSizeRefusal {
        input_shape: "DescribeApplicationStatusRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueExceedsMaximum {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The Capacity Manager data-export read states the member and nothing else, under the code
    // EC2 answers for a parameter value it cannot use.
    RecordedPageSizeRefusal {
        input_shape: "DescribeCapacityManagerDataExportsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ParameterNotValid {
            parameter: "MaxResults",
        },
    },
    // The Networking Flexible Cost Allocation policy read answers the code EC2 gives for a
    // parameter whose value it cannot use, over the sentence every paged read of this service
    // whose own wording is not recorded answers — the sentence AWS was recorded answering it
    // with, which is why only the CODE is named here.
    RecordedPageSizeRefusal {
        input_shape: "DescribeNetworkingFlexCostAllocationPoliciesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
    // The root-volume replacement read states the RULE a page size below its floor broke — a
    // page size has to be positive — rather than the value or the bound.
    RecordedPageSizeRefusal {
        input_shape: "DescribeReplaceRootVolumeTasksRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::PositiveParameter {
            parameter: "MaxResults",
        },
    },
    // The VPC endpoint association read is refused by the core parameter validator, whose
    // sentence EXCLUDES the bound by naming the largest page size it refuses (`MaxResults2`,
    // `@range` 1..100, so the sentence states 0).
    RecordedPageSizeRefusal {
        input_shape: "DescribeVpcEndpointAssociationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ValueForParameterPastBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The three AMI-usage surfaces state the member in the lowerCamel the wire spells it and the
    // smallest page they serve. The image-findings read is the one of the three recorded
    // carrying EC2's `InvalidParameter` — the code for a parameter the service cannot use — where
    // the two report reads carry its parameter-VALUE code, so each keeps the code its caller
    // recorded.
    RecordedPageSizeRefusal {
        input_shape: "GetImageFindingsRequest",
        below_smallest_code: INVALID_PARAMETER,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // `DescribeImageUsageReportEntriesMaxResults` and `DescribeImageUsageReportsMaxResults`
    // publish a minimum and NO maximum
    // (`smithy_query(query="operation",operation="DescribeImageUsageReports")`), so these two
    // surfaces can only ever be refused on the floor.
    RecordedPageSizeRefusal {
        input_shape: "DescribeImageUsageReportEntriesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeImageUsageReportsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The volume-modification report's `MaxResults` is a plain `Integer` with no `@range`
    // (`smithy_query(query="operation",operation="DescribeVolumesModifications")`), so the floor
    // the service behind it pages with is enforced by the operation
    // ([`ENFORCED_PAGE_SIZE_MINIMUMS`]) and the refusal is the core parameter validator's own
    // sentence, naming the member as the model declares it and EXCLUDING the bound it states.
    RecordedPageSizeRefusal {
        input_shape: "DescribeVolumesModificationsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: "than",
        },
    },
    // The Elastic IP address TRANSFER read serves no page larger than the ceiling it enforces
    // ([`ENFORCED_PAGE_SIZE_MAXIMUMS`]), and states it in the core validator's own sentence with
    // the comparison worded `less`, naming the member in the lowerCamel the wire spells it,
    // under EC2's own page-size code.
    RecordedPageSizeRefusal {
        input_shape: "DescribeAddressTransfersRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ValueForParameterLess {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The fast-snapshot-restore read publishes a `@range` whose minimum is ZERO
    // (`smithy_query(query="operation",operation="DescribeFastSnapshotRestores")`), so a page
    // of NONE passes the model's own envelope and the floor the read pages with is enforced by
    // the operation ([`ENFORCED_PAGE_SIZE_MINIMUMS`]); it states the RULE such a value broke
    // rather than the bound, naming the member as the model declares it. Recorded for the floor
    // alone, so a page size above the ceiling keeps the sentence every paged operation whose
    // own wording is not recorded answers.
    RecordedPageSizeRefusal {
        input_shape: "DescribeFastSnapshotRestoresRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::PerBound {
            below_smallest: &PageSizeWording::ParameterMustBePositive {
                parameter: "MaxResults",
            },
            // Past its CEILING the same read names the value and the member and then states the
            // bound as a rule the parameter is held to, admitting the bound itself
            // (`DescribeFastSnapshotRestoresMaxResults`, `@range` 0..200, so the ceiling it
            // states is its own).
            above_largest: &PageSizeWording::ValueThenParameterAgainstBound {
                parameter: "MaxResults",
            },
        },
    },
    // The IPv6 address POOL read states the whole window of page sizes it serves, with the floor
    // stated exclusively ([`IPV6_POOLS_STATED_PAGE_SIZE_WINDOW`]), under EC2's own page-size
    // code.
    RecordedPageSizeRefusal {
        input_shape: "DescribeIpv6PoolsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedMaximumResultsWithinWindow {
            stated: IPV6_POOLS_STATED_PAGE_SIZE_WINDOW,
        },
    },
    // The read of an account's TAGS is refused by EC2's core parameter validator, in the
    // sentence that names the member in the lowerCamel the wire spells it and EXCLUDES the
    // bound it states ("greater than 5" for the floor of the range its `MaxResults` publishes),
    // under the code EC2 answers for a parameter carrying a value it cannot use. Its member is a
    // plain `Integer` with no `@range`
    // (`smithy_query(query="operation",operation="DescribeTags")`), so the published range it
    // states is enforced by the operation ([`TAG_REPORT_PAGE_SIZE_RANGE`]).
    RecordedPageSizeRefusal {
        input_shape: "DescribeTagsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "maxResults",
            clause: "than",
        },
    },
    // The route server ENDPOINT read states the ceiling its page size may not pass, naming the
    // member as the model declares it and nothing of the request at all
    // (`RouteServerMaxResults`, `@range` 5..1000, so the bound it states is its own), under the
    // code EC2 answers for a parameter carrying a value it cannot use. Recorded for the ceiling
    // alone — a page BELOW its published floor is one this read serves
    // ([`crate::service::PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE`]) — so a value that is no
    // page size at all keeps the code and the sentence every read whose own refusal is not
    // recorded answers.
    RecordedPageSizeRefusal {
        input_shape: "DescribeRouteServerEndpointsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ParameterNotMoreThanBound,
    },
    // The two SECONDARY network reads are refused by the core parameter validator with the
    // comparison worded `less` rather than `smaller`, naming the member in the lowerCamel the
    // wire spells it, under the parameter-value code on EITHER side of the range their members
    // publish (`DescribeSecondaryInterfacesMaxResults` and `DescribeSecondaryNetworksMaxResults`,
    // `@range` 5..1000 each, so each states its own bound).
    RecordedPageSizeRefusal {
        input_shape: "DescribeSecondaryInterfacesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameterLess {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    RecordedPageSizeRefusal {
        input_shape: "DescribeSecondaryNetworksRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameterLess {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The read of the security groups a VPC can be used with words that same sentence, with the
    // member spelled the way the wire spells it (`GetSecurityGroupsForVpcRequestMaxResults`,
    // `@range` 5..1000).
    RecordedPageSizeRefusal {
        input_shape: "GetSecurityGroupsForVpcRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameterLess {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The DHCP option set read is refused by that same validator naming the member as the MODEL
    // declares it and admitting the bound (`DescribeDhcpOptionsMaxResults`, `@range` 5..1000, so
    // the bound it states is its own), with the comparison read off the bound that was missed.
    RecordedPageSizeRefusal {
        input_shape: "DescribeDhcpOptionsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
    // The service-link virtual interface read is refused by the request-PARAMETER layer, which
    // names the member as the model declares it and the value in UNSPACED parentheses and states
    // no reason after the separating space, under the parameter-value code. Recorded past its
    // CEILING: a page below its published floor is one this read serves
    // ([`crate::service::PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE`]), so the floor code here
    // is only ever reached by a value that is no page size at all, and keeps this service's own.
    RecordedPageSizeRefusal {
        input_shape: "DescribeServiceLinkVirtualInterfacesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ParameterLayer {
            parameter: "MaxResults",
        },
    },
    // The VPC block-public-access EXCLUSION read states the value in unspaced parentheses and
    // then the WHOLE interval its page size has to fall inside
    // ([`VPC_BLOCK_PUBLIC_ACCESS_EXCLUSIONS_PAGE_SIZE_RANGE`]), whichever end the value fell
    // outside.
    RecordedPageSizeRefusal {
        input_shape: "DescribeVpcBlockPublicAccessExclusionsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueWithinStatedInterval {
            parameter: "MaxResults",
            published: VPC_BLOCK_PUBLIC_ACCESS_EXCLUSIONS_PAGE_SIZE_RANGE,
        },
    },
    // The read of WHAT A REFERENCE TO AN IMAGE IS states the member in the lowerCamel the wire
    // spells it and the smallest page it serves, and nothing of the request. Its
    // `DescribeImageReferencesMaxResults` publishes a minimum and NO maximum
    // (`smithy_query(query="operation",operation="DescribeImageReferences")`), so this surface
    // can only ever be refused on the floor.
    RecordedPageSizeRefusal {
        input_shape: "DescribeImageReferencesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedValueAgainstBound {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The read of the AMI an instance was launched from states the whole range of page sizes it
    // serves ([`INSTANCE_IMAGE_METADATA_PAGE_SIZE_RANGE`]) and nothing of the request, whichever
    // end the value fell outside.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceImageMetadataRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ResultsPerPageWithinRange {
            published: INSTANCE_IMAGE_METADATA_PAGE_SIZE_RANGE,
        },
    },
    // The EC2 Instance Connect endpoint read states the value the request asked for and then the
    // whole window of page sizes it serves ([`INSTANCE_CONNECT_ENDPOINT_PAGE_SIZE_RANGE`]),
    // whichever end the value fell outside, under EC2's own page-size code.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceConnectEndpointsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::RequestedMaxResultsWithinRange {
            published: INSTANCE_CONNECT_ENDPOINT_PAGE_SIZE_RANGE,
        },
    },
    // The read of a managed prefix list's ENTRIES states the limit the service behind it holds a
    // page size to ([`MANAGED_PREFIX_LIST_ENTRY_STATED_PAGE_SIZE_LIMIT`]) rather than the bound
    // the member's own `@range` publishes, with the relation worded the one way on either bound —
    // the sentence the describe of the prefix lists themselves words off its bound
    // ([`PageSizeWording::AgainstLimit`]) with the limit it names carried instead.
    RecordedPageSizeRefusal {
        input_shape: "GetManagedPrefixListEntriesRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::AgainstStatedLimit {
            limit: MANAGED_PREFIX_LIST_ENTRY_STATED_PAGE_SIZE_LIMIT,
        },
    },
    // The read of WHICH ID FORMAT A PRINCIPAL USES names the member as the model declares it and
    // states the whole range of page sizes it serves
    // ([`PRINCIPAL_ID_FORMAT_PAGE_SIZE_RANGE`]), with no stop at the end and nothing of the
    // request in it.
    RecordedPageSizeRefusal {
        input_shape: "DescribePrincipalIdFormatRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ShouldBeInRange {
            published: PRINCIPAL_ID_FORMAT_PAGE_SIZE_RANGE,
        },
    },
    // The public IPv4 POOL read is refused by the core parameter validator with the comparison
    // worded `less` rather than `smaller`, naming the member in the lowerCamel the wire spells it,
    // under EC2's own page-size code on either side of the range its `PoolMaxResults` publishes.
    RecordedPageSizeRefusal {
        input_shape: "DescribePublicIpv4PoolsRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::ValueForParameterLess {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The LOCKED SNAPSHOT read is refused at AWS's MODEL layer: its answer is that layer's own
    // validation clause for the value, under EC2's generic invalid-request code rather than a
    // page-size one, naming the page size by the name that layer gives it
    // ([`LOCKED_SNAPSHOT_PAGE_SIZE_MEMBER`]) rather than by the member the wire carries — the same
    // pair this read answers for a malformed `SnapshotIds` entry.
    RecordedPageSizeRefusal {
        input_shape: "DescribeLockedSnapshotsRequest",
        below_smallest_code: INVALID_REQUEST,
        above_largest_code: INVALID_REQUEST,
        wording: PageSizeWording::ValidationClause {
            parameter: LOCKED_SNAPSHOT_PAGE_SIZE_MEMBER,
        },
    },
    // The AMI STORE TASK read names the parameter in the form the CLI spells it
    // ([`STORE_IMAGE_TASK_PAGE_SIZE_PARAMETER`]), states the whole window of page sizes it serves
    // ([`STORE_IMAGE_TASK_PAGE_SIZE_RANGE`]) and then the value the request asked for, under
    // EC2's generic invalid-request code on either bound — this surface answers the window it
    // serves rather than the bound that was missed, so a value that is no page size at all earns
    // the same answer as one past the ceiling. A page BELOW its published floor is one this read
    // SERVES ([`crate::service::PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE`]), so its floor
    // refusal is only ever reached by a value that is no page size at all.
    RecordedPageSizeRefusal {
        input_shape: "DescribeStoreImageTasksRequest",
        below_smallest_code: INVALID_REQUEST,
        above_largest_code: INVALID_REQUEST,
        wording: PageSizeWording::ValueNotValidWithinRange {
            parameter: STORE_IMAGE_TASK_PAGE_SIZE_PARAMETER,
            published: STORE_IMAGE_TASK_PAGE_SIZE_RANGE,
        },
    },
    // The AMI RECYCLE BIN report names the parameter in the form the CLI spells it
    // ([`crate::state::RECYCLE_BIN_PAGE_SIZE_PARAMETER`]) and states the whole window of page
    // sizes it serves ([`crate::state::IMAGE_RECYCLE_BIN_PAGE_SIZE_RANGE`], the `@range` its own
    // `ListImagesInRecycleBinMaxResults` publishes), echoing no part of the request, under EC2's
    // generic invalid-request code. The sentence states both bounds, so it is this read's answer
    // whichever end the value fell outside.
    RecordedPageSizeRefusal {
        input_shape: "ListImagesInRecycleBinRequest",
        below_smallest_code: INVALID_REQUEST,
        above_largest_code: INVALID_REQUEST,
        wording: PageSizeWording::SpecifyValueWithinRange {
            parameter: crate::state::RECYCLE_BIN_PAGE_SIZE_PARAMETER,
            published: crate::state::IMAGE_RECYCLE_BIN_PAGE_SIZE_RANGE,
        },
    },
    // The EGRESS-ONLY internet gateway read is refused by the core parameter validator, which
    // names the member in the lowerCamel the wire spells it, writes the value in UNSPACED
    // parentheses and states the bound EXCLUSIVELY on either end ("greater than 5" for the floor,
    // "less than 255" for the ceiling), under the code EC2 answers for a parameter carrying a value
    // it cannot use. Each bound is read off the member's own `@range`
    // (`DescribeEgressOnlyInternetGatewaysMaxResults`, 5..255) rather than written here.
    RecordedPageSizeRefusal {
        input_shape: "DescribeEgressOnlyInternetGatewaysRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameterUnspaced {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: "than",
        },
    },
    // The INSTANCE CREDIT SPECIFICATION read answers EC2's generic invalid-request code, in the
    // sentence that states the value the request asked for, the whole window of page sizes it
    // serves ([`INSTANCE_CREDIT_SPECIFICATION_PAGE_SIZE_RANGE`]) and what the caller is to do about
    // it. The sentence states BOTH bounds, so it is this read's answer whichever end the value fell
    // outside.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceCreditSpecificationsRequest",
        below_smallest_code: INVALID_REQUEST,
        above_largest_code: INVALID_REQUEST,
        wording: PageSizeWording::ValueWithinWindowToRetry {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            published: INSTANCE_CREDIT_SPECIFICATION_PAGE_SIZE_RANGE,
        },
    },
    // The read of an Elastic IP address's ATTRIBUTES states the whole window of page sizes the
    // service behind it serves, with the floor stated exclusively
    // ([`ADDRESS_ATTRIBUTE_STATED_PAGE_SIZE_WINDOW`], whose ceiling is also the largest page it
    // serves — [`ENFORCED_PAGE_SIZE_MAXIMUMS`] — below the maximum its `AddressMaxResults`
    // publishes), under EC2's own page-size code. The sentence states both bounds, so it is this
    // read's answer whichever end the value fell outside.
    RecordedPageSizeRefusal {
        input_shape: "DescribeAddressesAttributeRequest",
        below_smallest_code: INVALID_MAX_RESULTS,
        above_largest_code: INVALID_MAX_RESULTS,
        wording: PageSizeWording::SpecifiedMaximumResultsWithinWindow {
            stated: ADDRESS_ATTRIBUTE_STATED_PAGE_SIZE_WINDOW,
        },
    },
    // The LAUNCH TEMPLATE read states the whole range of page sizes it allows and nothing of the
    // request (`DescribeLaunchTemplatesMaxResults`, `@range` 1..200, so the bounds it states are
    // its own — [`LAUNCH_TEMPLATE_PAGE_SIZE_RANGE`]), under the code EC2 answers for a parameter
    // carrying a value it cannot use rather than this service's own page-size code.
    RecordedPageSizeRefusal {
        input_shape: "DescribeLaunchTemplatesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::MaximumResultsAllowedWithinRange {
            published: LAUNCH_TEMPLATE_PAGE_SIZE_RANGE,
        },
    },
    // The NAT GATEWAY read is refused at AWS's MODEL layer: its answer is that layer's own
    // validation clause for the value, naming the page size in the lowerCamel the wire spells it
    // (`DescribeNatGatewaysMaxResults`, `@range` 5..1000, so the bound the clause states is its
    // own), under EC2's code for a parameter the service cannot use.
    RecordedPageSizeRefusal {
        input_shape: "DescribeNatGatewaysRequest",
        below_smallest_code: INVALID_PARAMETER,
        above_largest_code: INVALID_PARAMETER,
        wording: PageSizeWording::ValidationClause {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The ClassicLink instance read is refused by EC2's core parameter validator, which names the
    // member in the lowerCamel the wire spells it and EXCLUDES the bound it states ("greater than
    // 5" for the floor of the range its `DescribeClassicLinkInstancesMaxResults` publishes,
    // `@range` 5..1000 — `smithy_query(query="operation",operation="DescribeClassicLinkInstances")`
    // — so the bound it names is its own), under the code EC2 answers for a parameter carrying a
    // value it cannot use rather than this service's own page-size code. Its caller recorded the
    // FLOOR sentence; the ceiling words that same validator's sentence off its own bound
    // ("smaller than 1000"), because whether a surface's sentence ADMITS the bound or excludes it
    // is a property of the words that surface uses and not of the end of the range they state —
    // which is why the one `clause` covers both ends here, exactly as it does for the security
    // group describe whose refusals were recorded at either end of its own range.
    RecordedPageSizeRefusal {
        input_shape: "DescribeClassicLinkInstancesRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
            clause: "than",
        },
    },
    // The application-status CHECK read quotes the value and then states the whole window of page
    // sizes it serves, naming the member as the model declares it
    // (`smithy_query(query="operation",operation="DescribeApplicationStatusChecks")` reports
    // `DescribeApplicationStatusChecksMaxResults`, `@range` 5..100, so the bounds the sentence
    // states are its own — [`APPLICATION_STATUS_CHECKS_PAGE_SIZE_RANGE`]), under the code EC2
    // answers for a parameter carrying a value it cannot use. The sentence names both bounds, so
    // it is this surface's answer on either one — the same sentence the ASSOCIATION read beside it
    // words off its own range.
    RecordedPageSizeRefusal {
        input_shape: "DescribeApplicationStatusChecksRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::InvalidValueWithinRange {
            parameter: "MaxResults",
            published: APPLICATION_STATUS_CHECKS_PAGE_SIZE_RANGE,
        },
    },
    // The instance event window read is refused at AWS's MODEL layer: its answer is that layer's
    // own validation clause for the value, naming the page size in the lowerCamel the wire spells
    // it (`ResultRange`, `@range` 20..500 —
    // `smithy_query(query="operation",operation="DescribeInstanceEventWindows")` — so the bound
    // the clause states is its own), under the code EC2 answers for a parameter carrying a value it
    // cannot use. Recorded past its CEILING: a page BELOW its published floor is one this read
    // serves ([`crate::service::PAGE_SIZES_SERVED_OUTSIDE_THE_MODELLED_RANGE`]), so the floor here
    // is only ever reached by a value that is no page size at all.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceEventWindowsRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValidationClause {
            parameter: DEFAULT_PAGE_SIZE_WORDING.0,
        },
    },
    // The instance TOPOLOGY read states the whole range of page sizes it serves and nothing of the
    // request (`smithy_query(query="operation",operation="DescribeInstanceTopology")` reports
    // `DescribeInstanceTopologyMaxResults`, `@range` 1..100, so the bounds it states are its own —
    // [`INSTANCE_TOPOLOGY_PAGE_SIZE_RANGE`]), whichever end the value fell outside, under the code
    // EC2 answers for a parameter carrying a value it cannot use.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInstanceTopologyRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ResultsPerPageWithinRange {
            published: INSTANCE_TOPOLOGY_PAGE_SIZE_RANGE,
        },
    },
    // The internet gateway read is refused by that same core parameter validator naming the member
    // as the MODEL declares it and ADMITTING the bound it states
    // (`smithy_query(query="operation",operation="DescribeInternetGateways")` reports
    // `DescribeInternetGatewaysMaxResults`, `@range` 5..1000, so the bound it names is its own),
    // under the parameter-value code — the same pair the VPC and subnet describes beside it answer.
    RecordedPageSizeRefusal {
        input_shape: "DescribeInternetGatewaysRequest",
        below_smallest_code: INVALID_PARAMETER_VALUE,
        above_largest_code: INVALID_PARAMETER_VALUE,
        wording: PageSizeWording::ValueForParameter {
            parameter: "MaxResults",
            clause: DEFAULT_PAGE_SIZE_WORDING.1,
        },
    },
];

/// The `(minimum, maximum)` page size the INSTANCE CREDIT SPECIFICATION read publishes: the
/// `@range` of `DescribeInstanceCreditSpecificationsMaxResults`, the shape its `MaxResults`
/// targets (`smithy_query(query="operation",operation="DescribeInstanceCreditSpecifications")`),
/// which is also the window its own refusal states.
///
/// Named beside the wording that STATES it, because that sentence carries the whole window while
/// the constraint walk reports only the bound a value missed — so the bound enforced and the
/// bounds stated cannot drift apart.
pub const INSTANCE_CREDIT_SPECIFICATION_PAGE_SIZE_RANGE: (i32, i32) = (5, 1000);

/// The `(minimum, maximum)` page size the EC2 Instance Connect endpoint read publishes: the
/// `@range` of `InstanceConnectEndpointMaxResults`, the shape its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeInstanceConnectEndpoints")`).
///
/// Named beside the wording that STATES it, because that sentence carries the whole window while
/// the constraint walk reports only the bound a value missed — so the bound enforced and the
/// bounds stated cannot drift apart.
pub const INSTANCE_CONNECT_ENDPOINT_PAGE_SIZE_RANGE: (i32, i32) = (1, 50);

/// The page-size limit the read of a managed prefix list's ENTRIES STATES in its own refusal.
///
/// AWS words that sentence with this limit, which is not the maximum the member's own `@range`
/// publishes (`PrefixListMaxResults`, 1..100,
/// `smithy_query(query="operation",operation="GetManagedPrefixListEntries")`): the range a
/// request is held to is the model's, and this is only what the sentence says. Kept beside the
/// wording it belongs to so the two cannot drift apart.
pub const MANAGED_PREFIX_LIST_ENTRY_STATED_PAGE_SIZE_LIMIT: i32 = 1000;

/// The `(minimum, maximum)` page size the read of which id format a PRINCIPAL uses publishes: the
/// `@range` of `DescribePrincipalIdFormatMaxResults`
/// (`smithy_query(query="operation",operation="DescribePrincipalIdFormat")`). Named beside the
/// wording that states it, for the same reason.
pub const PRINCIPAL_ID_FORMAT_PAGE_SIZE_RANGE: (i32, i32) = (1, 1000);

/// The name AWS's MODEL layer gives the page size of the locked-snapshot read, which is the name
/// its validation clause states rather than the `MaxResults` the wire carries
/// (`smithy_query(query="operation",operation="DescribeLockedSnapshots")` reports the member as
/// `MaxResults`, targeting `DescribeLockedSnapshotsMaxResults`). Kept beside the wording it
/// belongs to so the clause and the member it names cannot drift apart.
pub const LOCKED_SNAPSHOT_PAGE_SIZE_MEMBER: &str = "pageSize";

/// The parameter the AMI STORE TASK read names its page size by in its own refusal: the form the
/// CLI spells that member in, which is the one AWS's sentence for this read states.
pub const STORE_IMAGE_TASK_PAGE_SIZE_PARAMETER: &str = "max-results";

/// The parameter the AMI STORE TASK read names its AMI ID SELECTION by in the refusal of the pair
/// that selection cannot be sent with: the wire query name of the member the request carried —
/// `DescribeStoreImageTasksRequest$ImageIds` reaches the wire as `ImageId.N`
/// (`smithy_query(query="shape",shape="DescribeStoreImageTasksRequest")` reports the member's
/// `xmlName` as `ImageId`) — hyphenated the way that sentence spells a parameter, which is the
/// SINGULAR this read's sentence states rather than the plural member name.
pub const STORE_IMAGE_TASK_IMAGE_IDS_PARAMETER: &str = "image-id";

/// The `(minimum, maximum)` page size the AMI STORE TASK read publishes: the `@range` of
/// `DescribeStoreImageTasksRequestMaxResults`
/// (`smithy_query(query="operation",operation="DescribeStoreImageTasks")`), which its own refusal
/// states in full. Named beside the wording that states it, for the same reason.
pub const STORE_IMAGE_TASK_PAGE_SIZE_RANGE: (i32, i32) = (1, 200);

/// The `(minimum, maximum)` page size the read of an application status check's ASSOCIATIONS
/// publishes: the `@range` of `DescribeApplicationStatusCheckAssociationsMaxResults`, the shape
/// its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeApplicationStatusCheckAssociations")`).
///
/// Named beside the wording that STATES it, because that sentence carries the whole interval
/// while the constraint walk reports only the bound a value missed — so the bound enforced and
/// the bounds stated cannot drift apart.
pub const APPLICATION_STATUS_CHECK_ASSOCIATIONS_PAGE_SIZE_RANGE: (i32, i32) = (5, 1000);

/// The `(minimum, maximum)` page size the application-status CHECK read publishes: the `@range`
/// of `DescribeApplicationStatusChecksMaxResults`, the shape its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeApplicationStatusChecks")`).
///
/// Named beside the wording that STATES it, because that sentence carries the whole interval
/// while the constraint walk reports only the bound a value missed — so the bound enforced and
/// the bounds stated cannot drift apart.
pub const APPLICATION_STATUS_CHECKS_PAGE_SIZE_RANGE: (i32, i32) = (5, 100);

/// The `(minimum, maximum)` page size the instance TOPOLOGY read publishes: the `@range` of
/// `DescribeInstanceTopologyMaxResults`, the shape its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeInstanceTopology")`).
///
/// Named beside the wording that STATES it, for the same reason.
pub const INSTANCE_TOPOLOGY_PAGE_SIZE_RANGE: (i32, i32) = (1, 100);

/// The `(minimum, maximum)` page size the read of a VPC's block-public-access EXCLUSIONS
/// publishes: the `@range` of `DescribeVpcBlockPublicAccessExclusionsMaxResults`, the shape its
/// `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeVpcBlockPublicAccessExclusions")`).
///
/// Named beside the wording that STATES it, because that sentence carries the whole interval
/// while the constraint walk reports only the bound a value missed — so the bound enforced and
/// the bounds stated cannot drift apart.
pub const VPC_BLOCK_PUBLIC_ACCESS_EXCLUSIONS_PAGE_SIZE_RANGE: (i32, i32) = (5, 1000);

/// The `(minimum, maximum)` page size the read of the AMI an instance was launched from
/// publishes: the `@range` of `DescribeInstanceImageMetadataMaxResults`
/// (`smithy_query(query="operation",operation="DescribeInstanceImageMetadata")`), which is a
/// wider window than every other paged read of this service names — hence one constant per
/// member. Named beside the wording that states it, for the same reason.
pub const INSTANCE_IMAGE_METADATA_PAGE_SIZE_RANGE: (i32, i32) = (1, 1000);

/// The `(exclusive floor, inclusive ceiling)` the read of an account's IPv6 address pools
/// STATES in its page-size sentence, and whose ceiling is the largest page it serves
/// ([`ENFORCED_PAGE_SIZE_MAXIMUMS`]).
///
/// AWS words that sentence with these bounds, which are not the ones the member's own `@range`
/// publishes (`Ipv6PoolMaxResults`, 1..1000): the service behind the read pages with no page
/// larger than the ceiling here, and the sentence states the floor as the value a page size has
/// to be GREATER than. Kept beside the wording it belongs to so the two cannot drift apart.
pub const IPV6_POOLS_STATED_PAGE_SIZE_WINDOW: (i32, i32) = (0, 10);

/// The `(exclusive floor, inclusive ceiling)` the read of an Elastic IP address's ATTRIBUTES
/// STATES in its page-size sentence, and whose ceiling is the largest page it serves
/// ([`ENFORCED_PAGE_SIZE_MAXIMUMS`]).
///
/// AWS words that sentence with these bounds, which are not the ones the member's own `@range`
/// publishes (`AddressMaxResults`, 1..1000): the service behind the read pages with no page larger
/// than the ceiling here, and the sentence states the floor as the value a page size has to be
/// GREATER than. Kept beside the wording it belongs to so the two cannot drift apart.
pub const ADDRESS_ATTRIBUTE_STATED_PAGE_SIZE_WINDOW: (i32, i32) = (0, 100);

/// The `(minimum, maximum)` page size the LAUNCH TEMPLATE read publishes: the `@range` of
/// `DescribeLaunchTemplatesMaxResults`, the shape its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeLaunchTemplates")`), which is also the
/// range its own refusal states.
///
/// Named beside the wording that STATES it, because that sentence carries the whole range while
/// the constraint walk reports only the bound a value missed — so the bound enforced and the
/// bounds stated cannot drift apart.
pub const LAUNCH_TEMPLATE_PAGE_SIZE_RANGE: (i32, i32) = (1, 200);

/// The largest page the Elastic IP address TRANSFER read serves.
///
/// Its `MaxResults` publishes a `@range` maximum of 1000
/// (`smithy_query(query="operation",operation="DescribeAddressTransfers")`), which is the
/// ENVELOPE a request has to stay inside; the service behind it pages with no page larger than
/// this, and a request asking for a bigger one is REFUSED rather than served a page the read
/// does not serve — the ceiling counterpart of [`VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR`].
pub const ADDRESS_TRANSFER_PAGE_SIZE_CEILING: i32 = 10;

/// The smallest page the fast-snapshot-restore read serves: a page of NONE is not a page, and
/// this read's `MaxResults` is the one of this service whose published `@range` admits zero, so
/// the floor every paged read of this service keeps is enforced for it here
/// ([`SMALLEST_PAGE_SIZE`]).
pub const FAST_SNAPSHOT_RESTORE_PAGE_SIZE_FLOOR: i32 = SMALLEST_PAGE_SIZE;

/// The page-size CEILING the service behind an operation enforces BELOW the maximum its
/// `MaxResults` member's own `@range` publishes, keyed to the INPUT SHAPE — the one key that
/// names a member of ONE operation, exactly as the enforced floors are
/// ([`ENFORCED_PAGE_SIZE_MINIMUMS`], whose rule this is the other end of).
///
/// A member's `@range` is the ENVELOPE a request has to stay inside, which the boundary walk
/// already enforces; the operation behind it may page with no page LARGER than its own ceiling,
/// and a request asking for a bigger one is REFUSED rather than served a page the operation does
/// not serve. Keyed per operation because EC2 is not uniform here: an operation not named
/// carries only its member's published maximum.
pub const ENFORCED_PAGE_SIZE_MAXIMUMS: &[(&str, i32)] = &[
    ("DescribeTagsRequest", TAG_REPORT_PAGE_SIZE_RANGE.1),
    (
        "DescribeAddressTransfersRequest",
        ADDRESS_TRANSFER_PAGE_SIZE_CEILING,
    ),
    (
        "DescribeIpv6PoolsRequest",
        IPV6_POOLS_STATED_PAGE_SIZE_WINDOW.1,
    ),
    (
        "DescribeAddressesAttributeRequest",
        ADDRESS_ATTRIBUTE_STATED_PAGE_SIZE_WINDOW.1,
    ),
];

/// The ceiling the operation reading `input_shape` enforces on its page size
/// ([`ENFORCED_PAGE_SIZE_MAXIMUMS`]), or `None` when it publishes none below its member's own
/// `@range`.
pub fn enforced_page_size_maximum(input_shape: &str) -> Option<i32> {
    ENFORCED_PAGE_SIZE_MAXIMUMS
        .iter()
        .find(|(shape, _)| *shape == input_shape)
        .map(|(_, maximum)| *maximum)
}

/// The `(minimum, maximum)` page size the read of WHERE INSTANCE TYPES ARE OFFERED publishes:
/// the `@range` of `DITOMaxResults`, the shape its `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeInstanceTypeOfferings")`).
///
/// Named beside the wording that STATES it, because that sentence carries the whole interval
/// while the constraint walk reports only the bound a value missed — so the bound enforced and
/// the bounds stated cannot drift apart.
pub const INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE: (i32, i32) = (5, 1000);

/// The `(minimum, maximum)` page size the read of THE INSTANCE TYPES THEMSELVES publishes: the
/// `@range` of `DITMaxResults`
/// (`smithy_query(query="operation",operation="DescribeInstanceTypes")`), which is a smaller
/// window than [`INSTANCE_TYPE_OFFERINGS_PAGE_SIZE_RANGE`] — hence one constant per member.
pub const INSTANCE_TYPES_PAGE_SIZE_RANGE: (i32, i32) = (5, 100);

/// The `(minimum, maximum)` page size the Reachability Analyzer describes publish: the
/// `@range` of `NetworkInsightsMaxResults`, the shape their `MaxResults` targets
/// (`smithy_query(query="operation",operation="DescribeNetworkInsightsPaths")`).
///
/// Named here because the sentence those operations word states the whole range while the
/// constraint walk reports only the bound a value missed, and read by the handlers that cap
/// their own page size, so the bound enforced and the bound stated cannot drift apart.
pub const NETWORK_INSIGHTS_PAGE_SIZE_RANGE: (i32, i32) = (1, 100);

/// The `(minimum, maximum)` the IPAM discovery reads STATE in their page-size sentence.
///
/// AWS words that sentence with these bounds, which are not the ones the member's own `@range`
/// publishes (`IpamMaxResults`, 1..1000): the range a request is held to is the model's, and
/// this pair is only what the sentence says. Kept beside the wording it belongs to so the two
/// cannot drift apart.
pub const IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE: (i32, i32) = (100, 1000);

/// The `(minimum, maximum)` page size the per-pool read of an IPAM pool's allocations
/// publishes: the `@range` of `GetIpamPoolAllocationsMaxResults`, the shape its `MaxResults`
/// targets (`smithy_query(query="operation",operation="GetIpamPoolAllocations")`), which is
/// also the range AWS states in that read's own page-size sentence. Kept beside the wording it
/// belongs to so the two cannot drift apart.
pub const IPAM_POOL_ALLOCATION_PAGE_SIZE_RANGE: (i32, i32) = (1000, 100_000);

/// The page-size FLOOR the service behind an operation enforces ABOVE the minimum its
/// `MaxResults` member's own `@range` publishes, keyed to the INPUT SHAPE — the one key that
/// names a member of ONE operation, exactly as the page-size codes and sentences are keyed
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]).
///
/// A member's `@range` is the ENVELOPE a request has to stay inside, which the boundary walk
/// already enforces; the operation behind it may page with no page smaller than its own floor,
/// and a request asking for a smaller one is REFUSED rather than served a page the operation
/// does not serve. Keyed per operation because EC2 is not uniform here: an operation not named
/// carries only its member's published minimum.
///
/// The IPAM resource-discovery read of the accounts a discovery monitors is recorded refusing a
/// page size below 100 while its member's `IpamMaxResults` publishes a minimum of 1
/// (`smithy_query(query="operation",operation="GetIpamDiscoveredAccounts")`), stating the floor
/// and the ceiling its own sentence carries ([`IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE`]), so the
/// bound enforced is the one that sentence states.
///
/// The volume-modification report is the other end of the same rule: its `MaxResults` is a plain
/// `Integer` carrying no `@range` at all, so the member's type publishes no floor and the one the
/// read pages with is enforced here ([`VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR`]).
pub const ENFORCED_PAGE_SIZE_MINIMUMS: &[(&str, i32)] = &[
    ("DescribeTagsRequest", TAG_REPORT_PAGE_SIZE_RANGE.0),
    (
        "GetIpamDiscoveredAccountsRequest",
        IPAM_DISCOVERY_STATED_PAGE_SIZE_RANGE.0,
    ),
    (
        "DescribeVolumesModificationsRequest",
        VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR,
    ),
    (
        "DescribeFastSnapshotRestoresRequest",
        FAST_SNAPSHOT_RESTORE_PAGE_SIZE_FLOOR,
    ),
];

/// The `(minimum, maximum)` page size the read of an account's TAGS publishes: "This value can
/// be between 5 and 1000" (`DescribeTagsRequest$MaxResults`).
///
/// Its member is a plain `Integer` carrying no `@range` at all, so the boundary walk enforces
/// nothing for it and both bounds of that sentence are enforced by the operation
/// ([`ENFORCED_PAGE_SIZE_MINIMUMS`], [`ENFORCED_PAGE_SIZE_MAXIMUMS`]).
pub const TAG_REPORT_PAGE_SIZE_RANGE: (i32, i32) = (5, 1000);

/// The smallest page the volume-modification report pages with.
///
/// Its `MaxResults` is a plain `Integer` with no `@range` at all
/// (`smithy_query(query="operation",operation="DescribeVolumesModifications")`), so the member's
/// type says nothing about the floor and the service behind it enforces one at runtime: a page
/// size below five is refused rather than served a page the report does not serve. Five is the
/// floor the SIBLING reads of this API publish in the model itself — `DITOMaxResults` and
/// `TransitGatewayMaxResults` both carry `@range` 5..1000 — which is the value recorded for this
/// read too.
pub const VOLUME_MODIFICATION_REPORT_PAGE_SIZE_FLOOR: i32 = 5;

/// The floor the operation reading `input_shape` enforces on its page size
/// ([`ENFORCED_PAGE_SIZE_MINIMUMS`]), or `None` when it publishes none above its member's own
/// `@range`.
pub fn enforced_page_size_minimum(input_shape: &str) -> Option<i32> {
    ENFORCED_PAGE_SIZE_MINIMUMS
        .iter()
        .find(|(shape, _)| *shape == input_shape)
        .map(|(_, minimum)| *minimum)
}

/// Hold a request's `MaxResults` to the floor the operation reading `input_shape` enforces,
/// refusing a smaller page with that operation's own recorded page-size code and sentence
/// ([`recorded_page_size_code`], [`page_size_outside_range_message`]).
///
/// `Ok(())` for a request naming no page size — one that asks for no page size is not asking
/// for a page the operation will not serve — and for every operation that publishes no floor
/// above its member's `@range`. Judged from the REQUEST alone, so a handler answers it before
/// it reads any state: the value is outside what the operation pages with whatever the store
/// holds.
pub fn require_page_size_at_enforced_minimum<E>(
    input_shape: &str,
    max_results: Option<i32>,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let (Some(max_results), Some(minimum)) = (max_results, enforced_page_size_minimum(input_shape))
    else {
        return Ok(());
    };
    if max_results >= minimum {
        return Ok(());
    }
    Err(page_size_outside_enforced_bound(
        input_shape,
        max_results,
        minimum,
        PageSizeBound::Smallest,
    ))
}

/// Hold a request's `MaxResults` to the ceiling the operation reading `input_shape` enforces,
/// refusing a larger page with that operation's own recorded page-size code and sentence
/// ([`recorded_page_size_code`], [`page_size_outside_range_message`]).
///
/// The CEILING counterpart of [`require_page_size_at_enforced_minimum`], on exactly its terms:
/// `Ok(())` for a request naming no page size and for every operation that publishes no ceiling
/// below its member's `@range`, and judged from the REQUEST alone, so a handler answers it
/// before it reads any state.
pub fn require_page_size_at_enforced_maximum<E>(
    input_shape: &str,
    max_results: Option<i32>,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let (Some(max_results), Some(maximum)) = (max_results, enforced_page_size_maximum(input_shape))
    else {
        return Ok(());
    };
    if max_results <= maximum {
        return Ok(());
    }
    Err(page_size_outside_enforced_bound(
        input_shape,
        max_results,
        maximum,
        PageSizeBound::Largest,
    ))
}

/// Hold a request's `MaxResults` to BOTH bounds the operation reading `input_shape` enforces
/// beyond its member's published `@range`, the floor first.
///
/// The one call a paged read makes to apply its own window, so no handler can apply one end of
/// it and forget the other.
pub fn require_enforced_page_size<E>(
    input_shape: &str,
    max_results: Option<i32>,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    require_page_size_at_enforced_minimum(input_shape, max_results)?;
    require_page_size_at_enforced_maximum(input_shape, max_results)
}

/// The refusal a page size outside one of the bounds an operation enforces itself earns: that
/// operation's own recorded code for the end of the window the value fell outside, and the
/// sentence that operation words it in, with the bound it had to stay inside.
///
/// The ONE place both enforced-bound refusals are built, so the floor and the ceiling of one
/// operation cannot be answered with different codes or different sentences.
fn page_size_outside_enforced_bound<E>(
    input_shape: &str,
    value: i32,
    bound: i32,
    outside: PageSizeBound,
) -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::service_error(
        recorded_page_size_code(Some(input_shape), outside).unwrap_or(INVALID_MAX_RESULTS),
        400,
        page_size_outside_range_message(
            Some(input_shape),
            &value.to_string(),
            &bound.to_string(),
            outside,
        ),
    )
}

/// The `(parameter spelling, comparison clause)` a paged operation whose own wording is not
/// recorded answers: the member in the lowerCamel the rest of this service's `maxResults`
/// sentences name it in ([`max_results_below_bound_message`]), and the bound admitted — the
/// value a request may still ask for, which is what a `@range` bound means.
pub const DEFAULT_PAGE_SIZE_WORDING: (&str, &str) = ("maxResults", "than or equal to");

/// That same pair as the SENTENCE it words, which is what a paged operation whose own wording is
/// not recorded answers and what a surface recorded on ONE bound answers on the other
/// ([`PageSizeWording::recorded_below_smallest_only`]). The one definition of it, so the default
/// cannot be spelled two ways.
pub const DEFAULT_PAGE_SIZE_SENTENCE: PageSizeWording = PageSizeWording::ValueForParameter {
    parameter: DEFAULT_PAGE_SIZE_WORDING.0,
    clause: DEFAULT_PAGE_SIZE_WORDING.1,
};

/// Which bound of the page-size range an operation publishes a value fell outside.
///
/// EC2 words both in one sentence and varies one word between them, so the two are one value
/// here rather than two sentences that could drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSizeBound {
    /// Below the smallest page the operation serves: the sentence asks for a value GREATER
    /// than the bound.
    Smallest,
    /// Above the largest page it serves: the sentence asks for a value SMALLER than it.
    Largest,
}

impl PageSizeBound {
    /// The word EC2's sentence compares the value with.
    fn comparison(self) -> &'static str {
        match self {
            Self::Smallest => "greater",
            Self::Largest => "smaller",
        }
    }

    /// The same comparison worded `less` rather than `smaller`, for the surfaces recorded
    /// wording it that way ([`PageSizeWording::ValueForParameterLess`],
    /// [`PageSizeWording::ValueThenParameterAgainstBound`]): EC2's validators say both for one
    /// comparison, and which word a surface uses is a fact of that surface recorded by its
    /// caller.
    fn lesser_comparison(self) -> &'static str {
        match self {
            Self::Smallest => "greater",
            Self::Largest => "less",
        }
    }

    /// The word the sentences that state the BOUND rather than the value put the value in
    /// relation to it with: [`PageSizeWording::AgainstLimit`], which states the limit the
    /// request overshot, and [`PageSizeWording::ParameterAgainstBound`], which states the
    /// bound the parameter may not pass.
    fn relation(self) -> &'static str {
        match self {
            Self::Smallest => "smaller",
            Self::Largest => "larger",
        }
    }
}

/// Whether EC2's own refusal of a page size outside `input_shape`'s published range is
/// recorded, and the code it answers it with on the side of the range the value fell
/// `outside` — `None` for every operation that answers the code and the sentence every other
/// paged operation does.
pub fn recorded_page_size_code(
    input_shape: Option<&str>,
    outside: PageSizeBound,
) -> Option<&'static str> {    let recorded = recorded_page_size_refusal(input_shape)?;
    Some(match outside {
        PageSizeBound::Smallest => recorded.below_smallest_code,
        PageSizeBound::Largest => recorded.above_largest_code,
    })
}

/// EC2's recorded refusal for `input_shape`, or `None` when that operation's own refusal was
/// not recorded. `None` for the input shape too — a refusal given before any input shape was
/// read — so such a refusal takes the default rather than another request's wording.
fn recorded_page_size_refusal(input_shape: Option<&str>) -> Option<&'static RecordedPageSizeRefusal> {
    RECORDED_PAGE_SIZE_WORDINGS
        .iter()
        .find(|recorded| Some(recorded.input_shape) == input_shape)
}

/// The sentence EC2 words a page size outside `input_shape`'s published range with: that
/// operation's own recorded wording, or the one every paged operation whose wording is not
/// recorded answers ([`DEFAULT_PAGE_SIZE_WORDING`]).
pub fn page_size_wording(input_shape: Option<&str>) -> PageSizeWording {
    recorded_page_size_refusal(input_shape).map_or(DEFAULT_PAGE_SIZE_SENTENCE, |recorded| {
        recorded.wording
    })
}


/// How EC2 states a page size outside the range an operation publishes: the value the request
/// sent, in spaced parentheses, the parameter that carried it and the bound it has to stay
/// inside — "Value ( `<value>` ) for parameter `<parameter>` is invalid. Expecting a value
/// smaller than or equal to `<bound>`."
///
/// `input_shape` is the input being read, which chooses the wording
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]); `None` — a refusal given before any input shape was
/// read — takes the default. Every variable part comes from the request and the model: the
/// value as the caller sent it (already elided by the constraint walk, so echoing it cannot
/// amplify a request into an arbitrarily long response) and the bound off the member's own
/// `@range`, so an operation whose published range differs is refused with its own bound
/// rather than a copied number.
pub fn page_size_outside_range_message(
    input_shape: Option<&str>,
    value: &str,
    bound: &str,
    outside: PageSizeBound,
) -> String {
    page_size_wording(input_shape).message(value, bound, outside)
}

/// The ONE template every page-size sentence of this service is built from, so no two of them
/// can drift apart: only the parameter's spelling, the comparison clause and which bound was
/// missed vary.
pub fn page_size_message(
    parameter: &str,
    clause: &str,
    value: &str,
    bound: &str,
    outside: PageSizeBound,
) -> String {
    page_size_message_compared(parameter, outside.comparison(), clause, value, bound)
}

/// [`page_size_message`] with the COMPARISON word stated rather than read off the bound that
/// was missed, for the surfaces recorded wording it another way
/// ([`PageSizeWording::ValueForParameterLess`]): EC2's validators say `smaller` and `less` for
/// one comparison, and which word a surface uses is a fact of that surface recorded by its
/// caller. Both sentences are built here, so neither can drift from the other.
fn page_size_message_compared(
    parameter: &str,
    comparison: &str,
    clause: &str,
    value: &str,
    bound: &str,
) -> String {
    value_for_parameter_message(
        parameter,
        ValueSpacing::Spaced,
        comparison,
        clause,
        value,
        bound,
    )
}

/// How a page-size sentence sets the value off from the words around it.
///
/// EC2's validators write one space inside each parenthesis on some surfaces and none on others,
/// which is a fact of the surface recorded by its caller rather than of the value — so both forms
/// are the one template with this told apart, and neither can drift from the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueSpacing {
    /// `( <value> )`.
    Spaced,
    /// `(<value>)`.
    Unspaced,
}

impl ValueSpacing {
    /// `value` in the parentheses this spacing writes.
    fn around(self, value: &str) -> String {
        match self {
            Self::Spaced => format!("( {value} )"),
            Self::Unspaced => format!("({value})"),
        }
    }
}

/// The sentence EC2's core parameter validator words for a value a member cannot carry, built
/// from its parts: the value set off as this surface sets it off, the member as this surface
/// spells it, the comparison word and the clause that admits or excludes the bound.
///
/// The ONE place that sentence is formatted, so the surfaces that differ in the spacing, the
/// comparison or the clause cannot drift apart in anything else.
fn value_for_parameter_message(
    parameter: &str,
    spacing: ValueSpacing,
    comparison: &str,
    clause: &str,
    value: &str,
    bound: &str,
) -> String {
    format!(
        "Value {value} for parameter {parameter} is invalid. Expecting a value {comparison} \
         {clause} {bound}.",
        value = spacing.around(value),
    )
}

/// The input shapes whose operation refuses a value outside a member's published `@range` with
/// EC2's own [`INVALID_REQUEST`] rather than with the framework's model-constraint code.
///
/// EC2 answers no error SHAPES, so the code a refused `@range` carries is a fact of the
/// operation recorded by its callers, exactly as the page-size codes are
/// ([`RECORDED_PAGE_SIZE_WORDINGS`]): the snapshot-lock surface — whose `LockDuration` and
/// `CoolOffPeriod` are the periods a lock is asked for — is recorded answering `InvalidRequest`
/// for a period outside the range the model publishes, under AWS's own validation clause for
/// the value. Keyed to the INPUT SHAPE, the one key that names the members of ONE operation, so
/// every ranged member of an operation named here is refused in that operation's own code; an
/// operation not named here keeps the framework's own refusal whole.
pub const RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES: &[&str] = &["LockSnapshotRequest"];

/// Whether the operation reading `input_shape` refuses a value outside a member's published
/// `@range` with EC2's own [`INVALID_REQUEST`]
/// ([`RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES`]).
///
/// `None` — a refusal given before any input shape was read — is `false`, so such a refusal
/// keeps the framework's own answer rather than taking another request's.
pub fn range_refused_as_invalid_request(input_shape: Option<&str>) -> bool {
    input_shape.is_some_and(|shape| RANGE_REFUSED_AS_INVALID_REQUEST_INPUT_SHAPES.contains(&shape))
}

/// How EC2 refuses a page size outside the range an operation publishes: the two bounds of
/// that range and nothing of the request.
///
/// FIXED text apart from the bounds — the sentence states the whole rule rather than the
/// value at fault, so a caller reads the range it has to stay inside off any one refusal.
pub fn max_results_outside_published_range<E>(
    minimum: i32,
    maximum: i32,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(max_results_allowed_between_message(minimum, maximum))
}

/// That same sentence on its own: `Maximum results allowed are between <minimum> and <maximum>`.
///
/// The ONE definition of it, so the handlers that answer it for a page size they resolve
/// themselves ([`max_results_outside_published_range`]) and the reads whose recorded wording it is
/// ([`PageSizeWording::MaximumResultsAllowedWithinRange`]) cannot word it differently. Both bounds
/// are the ones that read publishes, so a read whose range differs states its own numbers.
pub fn max_results_allowed_between_message(minimum: i32, maximum: i32) -> String {
    format!("Maximum results allowed are between {minimum} and {maximum}")
}

/// How EC2 refuses an instance count outside the range the action publishes: the absolute
/// range, stated as the rule, with nothing of the request in it.
///
/// What the account or a Capacity Reservation can currently SATISFY is a different refusal:
/// this one is about the parameter's own published range, so it is answered before any
/// capacity is looked at.
///
/// The wording of the validators recorded answering it: the allocation of capacity out of a
/// Capacity Reservation and the resize of one. The CREATE of a Capacity Reservation words the
/// same rule its own way ([`instance_count_value_is_invalid`]) — EC2's per-operation
/// validators do not agree about how they state a count outside its range — so which sentence
/// an operation answers is a fact of that operation, recorded by its caller.
pub fn instance_count_outside_published_range<E>(
    range: &::std::ops::RangeInclusive<i32>,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "The instance count isn't valid. Enter a value between {} and {} instances, \
         and try again",
        range.start(),
        range.end(),
    ))
}

/// How EC2 refuses an instance count outside the range the action publishes on the validator
/// that states the VALUE: the count the REQUEST sent, then the member it sent it for and the
/// two bounds that member admits — `<value> is an invalid value for <Member>. <Member> must be
/// between <lowest> and <highest>.`
///
/// FIXED text apart from those three: the count comes from the request and the bounds from the
/// range the operation publishes, so an operation whose range differs states its own rather
/// than a number written down here. `member` is the member as the MODEL spells it, which is
/// how the sentence names it, so no operation answering this sentence can word the member a
/// second way. The wording recorded for the CREATE of a Capacity Reservation, where the
/// allocation operations beside it answer the range-only sentence
/// ([`instance_count_outside_published_range`]).
pub fn instance_count_value_is_invalid<E>(
    member: &str,
    value: i32,
    range: &::std::ops::RangeInclusive<i32>,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "{value} is an invalid value for {member}. {member} must be between {lowest} and \
         {highest}.",
        lowest = range.start(),
        highest = range.end(),
    ))
}

/// How EC2 refuses a request whose `MaxCount` is below its `MinCount`: one fixed sentence,
/// naming neither count.
///
/// The rule is about the two members' ORDER, not about either value, so the sentence names
/// no value — a caller that sent the pair already knows both.
pub fn maximum_instance_count_below_minimum<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value("Maximum instance count must not be smaller than minimum instance count")
}

/// How EC2 refuses a parameter whose value has to DIFFER from another parameter's: HTTP 400
/// `InvalidParameterValue`, naming the value the request sent, the parameter it sent it for
/// and the parameter whose value it may not repeat.
///
/// FIXED text apart from those three. Both names are the names the REQUEST uses for those
/// members, so an operation whose pair is spelled another way is refused with its own names
/// rather than with a pair written down here, and one definition serves every operation that
/// publishes such a pair — two of them cannot word this refusal differently. The rule is
/// about the request's own members, so a handler answers it before resolving either value
/// against the store. The value is echoed through [`echoed_resource_id`], so naming it cannot
/// amplify a request into an arbitrarily long response.
pub fn parameter_must_differ_from<E>(
    parameter: &str,
    value: &str,
    other_parameter: &str,
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(format!(
        "Invalid value {value} for {parameter}. The value of {parameter} needs to be \
         different to {other_parameter}",
        value = echoed_resource_id(value),
    ))
}

/// How EC2 refuses an `attribute` parameter naming a value the action cannot act on: the
/// value the request sent and the fixed sentence that says the service knows no such
/// attribute.
///
/// It does NOT enumerate the attributes the action does accept: a caller reads those from
/// the API reference, and an enumeration composed here would be this service's own
/// description of the rule rather than EC2's answer. One definition for every operation
/// that narrows an `*AttributeName` enum to the subset it serves. The value is echoed
/// through [`echoed_resource_id`], so naming it cannot amplify a request into an
/// arbitrarily long response.
pub fn unknown_attribute_parameter_value<E>(attribute: &str) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value(unknown_attribute_parameter_value_message(attribute))
}

/// The sentence [`unknown_attribute_parameter_value`] carries, on its own: `Value (<value>)
/// for parameter attribute is invalid. Unknown attribute.`
///
/// Named separately for the catalogs whose boundary refusal this service words itself
/// ([`crate::service::parameter_refusals`]): the wording belongs to the cause rather than to
/// the side of dispatch that found it, so the handler and the boundary read it from here.
pub fn unknown_attribute_parameter_value_message(attribute: &str) -> String {
    format!(
        "Value ({}) for parameter {ATTRIBUTE_PARAMETER} is invalid. Unknown attribute.",
        echoed_resource_id(attribute)
    )
}

/// How EC2 refuses an `attribute` parameter naming a value the action cannot act on, where the
/// answer names no value at all: the fixed sentence, end to end.
///
/// The OTHER of the two sentences EC2 carries for this cause, and the one the operations that
/// WRITE an attribute answer: `ModifySnapshotAttribute` and `ResetSnapshotAttribute` were
/// recorded answering exactly this for `productCodes` — "only volume creation permissions can
/// be modified" — where the describe beside them quotes the value it was given
/// ([`unknown_attribute_parameter_value`]). Which of the two an operation answers is a fact of
/// that operation, recorded by its caller; both carry the same `InvalidParameterValue` code.
///
/// Nothing of the request reaches the message, so there is nothing to echo or to bound.
pub fn unrecognized_attribute<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_value("Unrecognized attribute.")
}

/// How EC2 refuses an `attribute` parameter naming a value the action cannot act on where the
/// surface answers no attribute-specific refusal at all: HTTP 400 [`INVALID_REQUEST`] with the
/// fixed sentence `The request received was invalid.`
///
/// The THIRD of the sentences EC2 carries for this cause, and the one the AMI attribute surface
/// answers: the read and the reset of an image attribute were both recorded refusing a value
/// outside their catalog with the service's generic invalid-request code rather than with the
/// per-parameter one the instance, volume and snapshot surfaces answer
/// ([`unknown_attribute_parameter_value`] and [`unrecognized_attribute`]). Which of the three an
/// operation answers is a fact of that operation's surface, recorded by its caller.
///
/// Nothing of the request reaches the message, so there is nothing to echo or to bound.
pub fn attribute_request_is_invalid<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_request("The request received was invalid.")
}

/// How EC2 refuses a request that names more than one attribute type at once: the fixed
/// prefix and the attributes the REQUEST named, in the order the request's own members are
/// declared.
///
/// A request carrying two attributes is refused for naming two of them, whichever two they
/// are, so the names are taken from the request rather than from a pair written down here.
pub fn fields_for_multiple_attribute_types<E>(
    attributes: &[&str],
) -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_combination(format!(
        "Fields for multiple attribute types specified: {}",
        attributes.join(", ")
    ))
}

/// EC2's OTHER sentence for a request that names more than one attribute type at once: `The
/// request must contain a single attribute`, fixed text end to end.
///
/// One violation class, two recorded sentences — which one a modify answers is a fact of that
/// OPERATION rather than of the attributes, the same per-operation fact the pagination and
/// page-size refusals of this crate are recorded as. The instance attribute surface is recorded
/// answering this one, which names NO attribute back: it states the rule ("you can specify only
/// one attribute at a time") rather than what the request got wrong, so there is nothing of the
/// request to echo. The AMI, interface and VPC attribute surfaces keep the enumerating sentence
/// ([`fields_for_multiple_attribute_types`]).
pub const SINGLE_ATTRIBUTE_REQUIRED_MESSAGE: &str = "The request must contain a single attribute";

/// Refuse a request naming more than one attribute type on a surface recorded answering the fixed
/// sentence: HTTP 400 [`INVALID_PARAMETER_COMBINATION`] with
/// [`SINGLE_ATTRIBUTE_REQUIRED_MESSAGE`].
pub fn single_attribute_required<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_combination(SINGLE_ATTRIBUTE_REQUIRED_MESSAGE)
}

/// EC2's sentence for a request that names no attribute to modify at all.
///
/// Fixed text end to end: the request states no modification, so there is no value and no
/// member to name back. Public so a suite can assert the sentence this refusal carries without
/// writing it out a second time.
pub const NO_ATTRIBUTES_SPECIFIED: &str = "No attributes specified.";

/// How EC2 refuses a request whose attributes are named by the MEMBERS it carries and which
/// carries none of them: HTTP 400 [`INVALID_PARAMETER_COMBINATION`] with the fixed sentence
/// [`NO_ATTRIBUTES_SPECIFIED`].
///
/// The counterpart of [`fields_for_multiple_attribute_types`], which refuses a request naming
/// TWO of those members: what is wrong is the combination of parameters the request carries,
/// not one parameter it left out, so EC2 answers the combination class rather than
/// [`MISSING_PARAMETER`] — the attribute members are each optional, and the request named the
/// resource without saying anything to change about it.
///
/// The ONE definition of that refusal for the modify-attribute surfaces of this service, so no
/// two of them can word the same violation differently; nothing of the request reaches the
/// message, so there is nothing to echo or to bound.
pub fn no_attributes_specified<E>() -> crate::scaffolded::Scaffolded<E> {
    invalid_parameter_combination(NO_ATTRIBUTES_SPECIFIED)
}

/// How EC2 refuses a rule number outside the numbers a NUMBERED rule set admits: `Value
/// (<number>) for parameter ruleNumber is invalid. Rulenumber must be in range
/// <first>..<last>`.
///
/// Fixed text apart from two variable parts — the number the REQUEST wrote under the member,
/// and the bounds the rule set publishes — so an operation whose range differs is refused with
/// its own bounds rather than with a range copied from another. The member is named as EC2
/// names it in a message, `ruleNumber`.
///
/// The ONE definition of that sentence for the rule sets of this service whose range refusal
/// EC2 words that way: a network ACL's entries ([`NETWORK_ACL_ENTRY_RULE_NUMBERS`], whose
/// create, replace and delete all answer through it), so no two of them can word the same
/// violation differently. A Traffic Mirror filter's rules are recorded wording their own
/// range refusal instead ([`traffic_mirror_filter_rule_number_out_of_range`]), the wording
/// belonging to the rule set rather than to the violation class.
pub fn rule_number_out_of_range_message(number: i32, first: i32, last: i32) -> String {
    format!(
        "Value ({number}) for parameter ruleNumber is invalid. Rulenumber must be in range \
         {first}..{last}"
    )
}

/// One LIST member whose count bound AWS was recorded refusing in the words
/// [`list_exceeds_limit_message`] states: the input shape the member belongs to, and the path the
/// constraint walk reports the member itself under (its own name in lowerCamel, the spelling
/// `aws_smithy_schema_server::constraints::path` gives a member).
///
/// Keyed per member rather than per violation class because EC2 does not word this class one way:
/// the surfaces of one feature were recorded stating the limit differently from each other, so a
/// member whose wording is not recorded here keeps the framework's own clause rather than being
/// given another member's sentence.
#[derive(Debug, Clone, Copy)]
pub struct RecordedListCountRefusal {
    /// The input shape as the model names it, e.g. `DisassociateNetworkingFlexCostAllocationPolicyRequest`.
    pub input_shape: &'static str,
    /// The violation path of the list member itself, e.g. `fcaPolicyAssociationIds`.
    pub member_path: &'static str,
    /// Which of the two recorded sentences EC2 states this member's bound in.
    pub wording: ListCountWording,
}

/// The sentences EC2 was recorded stating a list's count bound in.
///
/// TWO of them, because the surfaces of one feature state the same class differently from each
/// other, so the wording is a fact of the MEMBER rather than of the violation class and a member
/// cannot be given another member's sentence.
#[derive(Debug, Clone, Copy)]
pub enum ListCountWording {
    /// `Value (list exceeds limit. Max limit: <maximum>.) for parameter <Member> is invalid.`
    MaxLimit,
    /// `Value (list size <count> exceeds maximum of <maximum>) for parameter <Member> is invalid.`
    ListSize,
}

/// Every list member recorded being refused in those words.
pub const RECORDED_LIST_COUNT_REFUSALS: &[RecordedListCountRefusal] = &[
    RecordedListCountRefusal {
        input_shape: "DisassociateNetworkingFlexCostAllocationPolicyRequest",
        member_path: "fcaPolicyAssociationIds",
        wording: ListCountWording::MaxLimit,
    },
    // The association call of the same feature, whose two resource lists carry the same class of
    // bound ("A request can associate up to 20 resources",
    // `AssociateNetworkingFlexCostAllocationPolicy`): the resources it names directly, and the
    // ones the scope it names is defined by. This surface states the bound in the other recorded
    // sentence, the one naming the SIZE the request sent beside the maximum.
    RecordedListCountRefusal {
        input_shape: "AssociateNetworkingFlexCostAllocationPolicyRequest",
        member_path: "networkResourceIds",
        wording: ListCountWording::ListSize,
    },
    RecordedListCountRefusal {
        input_shape: "AssociateNetworkingFlexCostAllocationPolicyRequest",
        member_path: "networkResourceScope.resourceIds",
        wording: ListCountWording::ListSize,
    },
    // The READ of the same feature's associations names its ids under the same member as the
    // disassociate above (`FcaPolicyAssociationIds`, `@length` 1..1000 here against the
    // disassociate's 1..100), so it states that bound in the sentence recorded for that MEMBER —
    // the wording belonging to the member rather than to the violation class: the limit it names is
    // the maximum this operation's own list publishes, read off the violation rather than written
    // here.
    RecordedListCountRefusal {
        input_shape: "DescribeNetworkingFlexCostAllocationPolicyAssociationsRequest",
        member_path: "fcaPolicyAssociationIds",
        wording: ListCountWording::MaxLimit,
    },
];

/// The member `path` names, of the input shape being read, when its count bound is one of them.
fn recorded_list_count_refusal(
    input_shape: Option<&str>,
    path: &str,
) -> Option<RecordedListCountRefusal> {
    let input_shape = input_shape?;
    RECORDED_LIST_COUNT_REFUSALS
        .iter()
        .find(|recorded| recorded.input_shape == input_shape && recorded.member_path == path)
        .copied()
}

/// Whether the member `path` names, of the input shape being read, is one of them.
pub fn list_count_refused_as_limit_exceeded(input_shape: Option<&str>, path: &str) -> bool {
    recorded_list_count_refusal(input_shape, path).is_some()
}

/// The sentence EC2 refuses the member `path` names with, for a list given `value` entries where
/// its own `@length` admits `maximum` — the wording recorded for THAT member
/// ([`RECORDED_LIST_COUNT_REFUSALS`]), or the first of the two for a member none is recorded for.
///
/// `value` is the list as the constraint walk displays it (`<count> items`), which is where the
/// count the request sent comes from for the sentence that states it.
pub fn list_count_refusal_message(
    input_shape: Option<&str>,
    path: &str,
    maximum: i64,
    value: Option<&str>,
) -> String {
    let member = list_count_refused_member_name(path);
    match recorded_list_count_refusal(input_shape, path).map(|recorded| recorded.wording) {
        Some(ListCountWording::ListSize) => {
            list_size_exceeds_maximum_message(&member, stated_list_size(value), maximum)
        }
        _ => list_exceeds_limit_message(&member, maximum),
    }
}

/// How many entries the list the constraint walk displayed as `value` held: the count in front of
/// the word the walk writes a collection's size as (`101 items`), or the maximum-plus-one a
/// refused list holds at least, for a display this reading does not recognise.
fn stated_list_size(value: Option<&str>) -> Option<u64> {
    value?
        .split_whitespace()
        .next()
        .and_then(|count| count.parse::<u64>().ok())
}

/// How EC2 refuses a list member given more entries than its own `@length` admits: `Value (list
/// exceeds limit. Max limit: <maximum>.) for parameter <Member> is invalid.`
///
/// Fixed text apart from two variable parts — the limit, which is the maximum the member's own
/// `@length` publishes, and the member as the model declares it ([`declared_member_name`]) — so a
/// member with another bound is refused with its own, and nothing of one run's request is written
/// into the template. The count the request sent is not part of the sentence: EC2 states the
/// limit rather than what was sent.
pub fn list_exceeds_limit_message(member: &str, maximum: i64) -> String {
    format!("Value (list exceeds limit. Max limit: {maximum}.) for parameter {member} is invalid.")
}

/// The OTHER sentence EC2 was recorded refusing an over-long list with: `Value (list size <count>
/// exceeds maximum of <maximum>) for parameter <Member> is invalid.`
///
/// Fixed text apart from three variable parts — the count the request sent, the maximum the
/// member's own `@length` publishes, and the member as the model declares it. A request whose
/// count this surface could not read states the maximum alone, there being nothing of the request
/// to put in its place.
pub fn list_size_exceeds_maximum_message(
    member: &str,
    count: Option<u64>,
    maximum: i64,
) -> String {
    match count {
        Some(count) => format!(
            "Value (list size {count} exceeds maximum of {maximum}) for parameter {member} is \
             invalid."
        ),
        None => format!(
            "Value (list size exceeds maximum of {maximum}) for parameter {member} is invalid."
        ),
    }
}

/// The member a list-count refusal NAMES, out of the path the constraint walk reports: the member
/// ITSELF, as the model declares it ([`declared_member_name`]), rather than the path from the
/// request's root to it.
///
/// A list nested inside a structure member is reported by the walk as `<structure>.<list>`, while
/// EC2 names the parameter at fault on its own — the way every other sentence of this surface
/// names one ([`rule_number_out_of_range_message`] naming `ruleNumber`, not the entry it belongs
/// to). So only the last segment of the path is the member, and a member at the request's own
/// root is unaffected.
pub fn list_count_refused_member_name(path: &str) -> String {
    declared_member_name(path.rsplit('.').next().unwrap_or(path))
}
