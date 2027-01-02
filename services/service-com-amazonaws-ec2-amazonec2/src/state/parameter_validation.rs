// SPDX-License-Identifier: CC0-1.0

//! EC2's request-PARAMETER validation refusal: what a request is answered when a member's
//! value is outside the FORM that parameter takes, decided before any resource is looked up.
//!
//! Some of this service's members are read by the request-parameter layer rather than by the
//! operation: that layer knows only the parameter's own name and the text the request sent
//! under it, so it refuses the VALUE (HTTP 400 [`INVALID_PARAMETER_VALUE`]) with a clause
//! that names the parameter's path and the value at fault, and it does so before the
//! operation runs — so a value outside the form is never answered as a resource that is
//! merely absent. A caller that mistyped an id learns the id is unreadable instead of
//! polling for a resource that could never appear.
//!
//! The wording is that layer's, not one operation's: the envelope
//! ([`ONE_PARAMETER_VALIDATION_ERROR`]) carries one clause per faulty parameter, and a
//! clause names the parameter the way the layer paths it ([`parameter_path`],
//! [`parameter_entry_path`]) and renders the value the way the layer prints it
//! ([`rendered_parameter_list`] for a list parameter). Every refusal of this class in the
//! crate is written here, so two operations cannot word one class two ways.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every
//! other primitive there.

use super::*;

/// The envelope the parameter layer wraps the clauses of ONE refusal in, for a request with
/// exactly one faulty parameter: the count of clauses, then the clauses themselves.
///
/// This crate refuses the FIRST parameter it finds at fault rather than walking the whole
/// request, so every refusal of this class carries exactly one clause and this is the whole
/// envelope.
pub const ONE_PARAMETER_VALIDATION_ERROR: &str = "1 validation error detected: ";

/// The path the parameter layer names a member by: the member's WIRE name — the name the
/// request sends it under — with a lower-case initial, as the recorded clauses of this class
/// spell it (`flowLogId` for the `FlowLogId.N` list of `DeleteFlowLogs`, whose model member
/// `FlowLogIds` carries the wire name `FlowLogId`).
///
/// The wire name is what the layer has: it reads the request's own parameters, not the
/// model's member names, so a member whose wire name differs from its model name is pathed
/// by the wire name.
pub fn parameter_path(wire_name: &str) -> String {
    let mut characters = wire_name.chars();
    match characters.next() {
        None => String::new(),
        Some(first) => first.to_lowercase().chain(characters).collect(),
    }
}

/// The path that layer names ONE ENTRY of a list parameter by, down to an entry's own
/// member: the list's [`parameter_path`], the entry's position counting from 1, the fixed
/// `member` segment the layer prints for a list element, and the entry member's own path —
/// `filter.2.member.name` for the `Name` of the second `Filter` a request sent.
///
/// `index` is a position in the list the REQUEST sent, counted from 1 the way the request's
/// own parameters are numbered, so the clause names the entry the caller has to fix.
pub fn parameter_entry_path(wire_name: &str, index: usize, entry_wire_name: &str) -> String {
    format!(
        "{list}.{index}.member.{entry}",
        list = parameter_path(wire_name),
        entry = parameter_path(entry_wire_name),
    )
}

/// How the parameter layer prints the value of a LIST parameter in a clause: the entries it
/// received, comma-separated, inside brackets — `[fl-02a1, fl-bogus]`.
///
/// The layer refuses the PARAMETER, so the clause carries the value the parameter holds,
/// which for a list is every entry the request sent and not only the entry at fault. Each
/// entry is bounded the way every refusal of this crate bounds a value the caller chose the
/// length of ([`echoed_resource_id`]).
pub fn rendered_parameter_list(values: &[String]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| echoed_resource_id(value))
            .collect::<Vec<String>>()
            .join(", "),
    )
}

/// Refuse a parameter whose value is outside the form that parameter takes: HTTP 400
/// [`INVALID_PARAMETER_VALUE`], with the one clause the parameter layer words for it —
/// the value in single quotes, the parameter's path, and the fixed `has an invalid format`.
///
/// `path` is the parameter's own path ([`parameter_path`] or [`parameter_entry_path`]) and
/// `value` is what the request sent, rendered the way the layer prints that parameter's
/// value (a list through [`rendered_parameter_list`], a plain member as itself). The echo is
/// held to [`MAX_ECHOED_RESOURCE_ID_CHARS`] per value, so no refusal reflects a request's
/// bytes back in full.
pub fn invalid_parameter_format<E>(path: &str, value: &str) -> Scaffolded<E> {
    invalid_parameter_value(parameter_format_violation_message(path, value))
}

/// The sentence [`invalid_parameter_format`] carries, for the one caller that words a refusal
/// without building the error channel: the service-wide seam that states EC2's own code and
/// sentence for a refusal the FRAMEWORK found against a rule the MODEL declares
/// ([`crate::service`]). The ONE template, so the refusal a handler gives and the refusal the
/// boundary gives for the same class cannot be worded two ways.
pub fn parameter_format_violation_message(path: &str, value: &str) -> String {
    format!("{ONE_PARAMETER_VALIDATION_ERROR}Value '{value}' at '{path}' has an invalid format")
}

/// The sentence that layer refuses a parameter whose value is outside the PATTERN the
/// parameter's own validator holds it to: the same envelope and the same `Value '<value>' at
/// '<path>'` opening as [`parameter_format_violation_message`], closed by the fixed
/// `failed to satisfy constraint: Member must satisfy regular expression pattern: ` and the
/// pattern itself.
///
/// The clause AWS words when a member is checked against a published regular expression
/// rather than merely read for its form, so the caller is told WHICH pattern the value has to
/// satisfy. `pattern` is the pattern that validator publishes, named by the member's own
/// module beside the reader that enforces it; `value` is what the request sent, bounded the
/// way every refusal of this crate bounds a value the caller chose the length of.
pub fn parameter_pattern_violation_message(path: &str, value: &str, pattern: &str) -> String {
    format!(
        "{ONE_PARAMETER_VALIDATION_ERROR}Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {pattern}",
        value = echoed_resource_id(value),
    )
}

/// The sentence that layer refuses a member whose value is outside the VALUE SET the
/// parameter's own validator holds it to: the same envelope and the same `Value '<value>' at
/// '<path>'` opening as [`parameter_format_violation_message`], closed by the fixed
/// `failed to satisfy constraint: Member must satisfy enum value set: ` and the words that set
/// holds, in brackets.
///
/// The clause AWS words when a member is checked against the value set it publishes rather than
/// against a parameter-specific rule, so the caller is told which words the member takes.
/// `offered` is the set as AWS states it — its ORDER is part of the fixed text, which is why it
/// is passed in rather than rendered from the generated catalog here — and `value` is what the
/// request sent, bounded the way every refusal of this crate bounds a value the caller chose the
/// length of.
pub fn parameter_enum_value_set_message(path: &str, value: &str, offered: &str) -> String {
    format!(
        "{ONE_PARAMETER_VALIDATION_ERROR}Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{offered}]",
        value = echoed_resource_id(value),
    )
}

/// The sentence that layer refuses a member whose value is outside the LENGTH BOUNDS the
/// parameter's own validator holds it to: the same envelope and the same `Value '<value>' at
/// '<path>'` opening as [`parameter_format_violation_message`], closed by the fixed
/// `failed to satisfy constraint: Member must satisfy constraint: ` and the two bounds, the
/// upper one first, each in that layer's own `Member must have length …` clause.
///
/// The clause AWS words when a member is checked against the length range its validator
/// publishes rather than merely read for its form, so the caller is told both bounds the value
/// has to sit between. `min` and `max` are the bounds that validator publishes, named by the
/// member's own module beside the reader that enforces them; `value` is what the request sent,
/// rendered the way the layer prints that parameter's value (a list through
/// [`rendered_parameter_list`], a plain member as itself).
pub fn parameter_length_violation_message(
    path: &str,
    value: &str,
    min: usize,
    max: usize,
) -> String {
    parameter_constraints_violation_message(path, value, &member_length_clauses(min, max))
}

/// The two clauses that layer states a member's LENGTH BOUNDS in, the upper one first, as the
/// recorded walks of this class order them.
pub fn member_length_clauses(min: usize, max: usize) -> Vec<String> {
    vec![
        format!("Member must have length less than or equal to {max}"),
        format!("Member must have length greater than or equal to {min}"),
    ]
}

/// The clause that layer states the PATTERN a member's value must satisfy in, as one entry of
/// the same constraint walk the length clauses sit in.
///
/// `pattern` is the regular expression that validator publishes, named by the member's own
/// module beside the reader that enforces it.
pub fn member_pattern_clause(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The sentence that layer refuses a member whose value fails the constraints its validator
/// publishes for it: the same envelope and the same `Value '<value>' at '<path>'` opening as
/// [`parameter_format_violation_message`], closed by the fixed `failed to satisfy constraint:
/// Member must satisfy constraint: ` and every clause the member has to satisfy, in brackets.
///
/// The WALK, rather than one clause: AWS states the whole constraint set of the member the
/// value failed — its length bounds ([`member_length_clauses`]) and its pattern
/// ([`member_pattern_clause`]) — so a caller is told every rule the value has to meet rather
/// than the first one it missed. `value` is what the request sent, rendered the way the layer
/// prints that parameter's value (a list through [`rendered_parameter_list`], a plain member as
/// itself), so each entry is already bounded by [`echoed_resource_id`].
pub fn parameter_constraints_violation_message(
    path: &str,
    value: &str,
    constraints: &[String],
) -> String {
    format!(
        "{ONE_PARAMETER_VALIDATION_ERROR}Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must satisfy constraint: [{clauses}]",
        clauses = constraints.join(", "),
    )
}

/// Refuse a member whose value fails the constraints that layer publishes for it: HTTP 400
/// [`INVALID_REQUEST`], with the one walk [`parameter_constraints_violation_message`] words
/// for it.
///
/// The CODE is the layer's own rather than a member-specific one, on exactly the terms
/// [`invalid_parameter_length`] takes it: the fault is that the request does not satisfy a
/// constraint the service publishes on the member, which no resource-specific code of the
/// operation covers.
pub fn invalid_parameter_constraints<E>(
    path: &str,
    value: &str,
    constraints: &[String],
) -> Scaffolded<E> {
    invalid_request(parameter_constraints_violation_message(
        path,
        value,
        constraints,
    ))
}

/// Refuse a member whose value is outside the length bounds that layer holds it to: HTTP 400
/// [`INVALID_REQUEST`], with the one clause [`parameter_length_violation_message`] words for
/// it.
///
/// The CODE is the layer's own rather than a member-specific one: the fault is that the
/// request does not satisfy a constraint the service publishes on the member, which no
/// resource-specific code of the operation covers ([`INVALID_REQUEST`]).
pub fn invalid_parameter_length<E>(
    path: &str,
    value: &str,
    min: usize,
    max: usize,
) -> Scaffolded<E> {
    invalid_request(parameter_length_violation_message(path, value, min, max))
}

/// The member name the parameter layer's `Invalid value for …` sentence names: the member as
/// the API spells it — upper camel — read off the path the constraint walk reports.
///
/// The path's LAST segment is the member (`dataQueries.1.member.metric` is a `Metric` of a
/// query the request listed), so a member carried inside a list entry is named by its own
/// name rather than by the list's.
pub fn parameter_member_name(path: &str) -> String {
    let member = path.rsplit('.').next().unwrap_or(path);
    let mut characters = member.chars();
    match characters.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().chain(characters).collect(),
    }
}

/// The sentence EC2's request-parameter layer words for a value outside the VALUE SET a
/// member publishes: the fixed `Invalid value for `, the member as the API spells it, `: `,
/// the value the request sent, and the fixed ` Valid values are: ` with the set in brackets.
///
/// `allowed` is the catalog that validator publishes — the modelled enum's own value set,
/// read off the generated catalog rather than written out here — and `value` is what the
/// request sent, bounded the way every refusal of this crate bounds a value the caller chose
/// the length of.
///
/// The ONE template for that sentence, so a refusal the boundary gives for a catalog this
/// service states EC2's code for ([`crate::service`]) and the one the handler that resolves
/// the same member gives cannot be worded two ways.
pub fn unpublished_enum_value_message(member: &str, value: &str, allowed: &[&str]) -> String {
    format!(
        "Invalid value for {member}: {value} Valid values are: [{allowed}]",
        value = echoed_resource_id(value),
        allowed = allowed.join(", "),
    )
}

/// Refuse a member whose value is outside the value set that layer holds it to: HTTP 400
/// [`INVALID_PARAMETER`] — the code that layer answers — with the one sentence
/// [`unpublished_enum_value_message`] words for it.
pub fn invalid_parameter_enum_value<E>(
    member: &str,
    value: &str,
    allowed: &[&str],
) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        unpublished_enum_value_message(member, value, allowed),
    )
}

/// The ONE sentence EC2's parameter layer words for a parameter a request left with no value at
/// all — `Parameter '<parameter>' cannot be empty.`
///
/// RECORDED. The fixed text is AWS's and the only variable part is the parameter, spelled the way
/// the refusal of THAT parameter was recorded spelling it — which for a list EC2 assembles out of
/// several request members is the name AWS's own validator gives that list rather than a member
/// this model declares. Nothing of the request is echoed: a parameter with no value has none to
/// state back.
pub fn empty_parameter_message(parameter: &str) -> String {
    format!("Parameter '{parameter}' cannot be empty.")
}

/// The FORM a value the model declares as a BLOB has to take: base64 text, which is how an
/// ec2Query request carries a blob member's bytes.
///
/// The screen that reads a blob parameter ahead of the framework's walk reports a value outside
/// this form as the structural violation it is ([`crate::service::blob_parameters`]), under this
/// name, and the wording side answers EC2's sentence for that class
/// ([`unreadable_blob_parameter_message`]) — the same seam the integer form is read and worded
/// through ([`INTEGER_LITERAL_FORM`]).
///
/// Named rather than written out as a pattern, which is what the integer form could be: what
/// decides whether a value is base64 is the codec crate that decodes it
/// ([`blob_parameter_is_readable`]), the same crate the framework's own reader decodes a blob
/// with, so the two cannot disagree about which values are unreadable.
pub const BASE64_PARAMETER_FORM: &str = "base64";

/// Whether `value` is text the base64 codec reads — the question the screen above asks of
/// every value a request writes under a member the model declares as a blob.
///
/// Asked through the codec crate rather than against an alphabet written here, because what
/// the handler receives is whatever that crate decodes: a value it reads is a blob the
/// operation gets to judge, and a value it does not is one no operation can be given. An
/// EMPTY value reads (as the empty blob), so a member a request wrote nothing under is left
/// to the refusal the operation words for a blob it was handed none of.
pub fn blob_parameter_is_readable(value: &str) -> bool {
    ::aws_smithy_types::base64::decode(value).is_ok()
}

/// How EC2 states a blob parameter it could not read: `Value for parameter <Member> is invalid.
/// Character sets beyond ASCII are not supported.`
///
/// RECORDED, and recorded for a value that is ALL ASCII: the refusal of an import whose public
/// key material was the key's own OpenSSH line, sent without being encoded — ASCII text that is
/// no base64 — carries exactly this sentence. So the class AWS words it for is "a blob parameter
/// this service could not read", whatever characters the value held, rather than a claim about
/// the characters of one request: the base64 alphabet is ASCII, so EC2 states the character set
/// it does take. Keyed on readability for that reason, and NOT on whether the value happened to
/// carry a character beyond ASCII — which would word two sentences for one recorded class.
///
/// It names the parameter as the API spells it ([`declared_member_name`] of the path the screen
/// reports) and echoes NO part of the value: the bytes a caller sent under a blob member are not
/// stated back, which is why this is [`beyond_ascii_parameter_message`] asked without a value.
pub fn unreadable_blob_parameter_message(member: &str) -> String {
    beyond_ascii_parameter_message(member, None)
}

/// The ONE sentence EC2 words for a parameter whose value is longer than the API publishes —
/// `Value (<value>) for parameter <parameter> is invalid. Length exceeds maximum of <max>.`,
/// and the same sentence without the parenthesis for a parameter whose value is not echoed
/// back.
///
/// RECORDED: the tail is AWS's own for this class and the head is the parameter template every
/// refused value of this API is stated in ([`beyond_ascii_parameter_message`] is the same
/// template with the other tail). `parameter` is spelled the way the refusal of THAT parameter
/// was recorded spelling it, `max` is the bound the model or the documentation publishes for
/// the member, and `value` — where the recorded refusal states it back — is what the request
/// sent. The ONE place this sentence is built, so no member's refusal can word the same class
/// a second way.
pub fn length_exceeded_parameter_message(
    parameter: &str,
    value: Option<&str>,
    max: usize,
) -> String {
    let sent = match value {
        None => String::new(),
        Some(value) => format!(" ({value})"),
    };
    format!("Value{sent} for parameter {parameter} is invalid. Length exceeds maximum of {max}.")
}

/// The ONE sentence EC2 words for a parameter whose value it does not take the characters of —
/// `Value (<value>) for parameter <parameter> is invalid. Character sets beyond ASCII are not
/// supported.`, and the same sentence without the parenthesis for a parameter whose value is
/// not echoed back (a BLOB member, whose bytes are not stated back to the caller).
///
/// RECORDED: the tail is AWS's own for this class, and the head is the parameter template
/// every refused value of this API is stated in. `parameter` is spelled the way the refusal
/// of THAT parameter was recorded spelling it — the wire name for a member EC2 names in
/// lowerCamel, the API's own spelling where it names it that way — and `value` is what the
/// request sent, echoed through [`echoed_resource_id`] so naming it cannot amplify a request
/// into an arbitrarily long response. A caller is told which parameter to fix whichever
/// member carried the value.
pub fn beyond_ascii_parameter_message(parameter: &str, value: Option<&str>) -> String {
    let sent = match value {
        None => String::new(),
        Some(value) => format!(" ({})", echoed_resource_id(value)),
    };
    format!(
        "Value{sent} for parameter {parameter} is invalid. Character sets beyond ASCII are \
         not supported."
    )
}

/// Is `allowed` one of the value sets the VPC flow-log surface's parameters take?
///
/// The flow-log operations are the ones whose members this service has recorded the parameter
/// layer validating — a `Filter` entry's name and a `FlowLogId` are each refused through it —
/// so a value outside one of THEIR catalogs is refused by that same layer rather than
/// reported as a model-constraint violation. Keyed on the TYPE's value set, the way every
/// catalog-keyed refusal of this crate is ([`is_modelled_catalog`] records that rule): the
/// traffic a flow log captures (`crate::ops::types::TRAFFIC_TYPE_VALUES`), where it publishes
/// (`LOG_DESTINATION_TYPE_VALUES`), what it monitors (`FLOW_LOGS_RESOURCE_TYPE_VALUES`) and
/// the file format it is delivered in (`DESTINATION_FILE_FORMAT_VALUES`) — none of which any
/// other operation of this model carries.
pub fn is_flow_log_parameter_catalog(allowed: &[String]) -> bool {
    [
        crate::ops::types::TRAFFIC_TYPE_VALUES,
        crate::ops::types::LOG_DESTINATION_TYPE_VALUES,
        crate::ops::types::FLOW_LOGS_RESOURCE_TYPE_VALUES,
        crate::ops::types::DESTINATION_FILE_FORMAT_VALUES,
    ]
    .iter()
    .any(|catalog| is_modelled_catalog(allowed, catalog))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path is the wire name with a lower-case initial, whatever case the wire name is in.
    #[test]
    fn a_parameter_path_lower_cases_the_wire_name_s_initial() {
        // (case, wire name, the path the layer names it by)
        let cases: [(&str, &str, &str); 5] = [
            ("one word", "Filter", "filter"),
            ("a compound name", "FlowLogId", "flowLogId"),
            ("already lower case", "nextToken", "nextToken"),
            ("a single letter", "N", "n"),
            ("nothing at all", "", ""),
        ];
        for (case, wire_name, expected) in cases {
            let actual = parameter_path(wire_name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the path {expected:?}, got {actual:?}"
            );
        }
    }

    /// An entry's path carries the list, its 1-based position and the entry's own member.
    #[test]
    fn an_entry_path_names_the_position_the_request_sent_it_at() {
        let actual = parameter_entry_path("Filter", 2, "Name");
        assert_eq!(
            actual, "filter.2.member.name",
            "expected the second filter's name, got {actual:?}"
        );
    }

    /// A list parameter's value prints as its entries in brackets, each bounded.
    #[test]
    fn a_list_parameter_prints_every_entry_it_received() {
        let one = rendered_parameter_list(&["fl-bogus".to_string()]);
        assert_eq!(one, "[fl-bogus]", "one entry: got {one:?}");
        let two = rendered_parameter_list(&["fl-bogus".to_string(), "fl-0".to_string()]);
        assert_eq!(two, "[fl-bogus, fl-0]", "two entries: got {two:?}");
        let long = "x".repeat(MAX_ECHOED_RESOURCE_ID_CHARS + 50);
        let bounded = rendered_parameter_list(&[long]);
        assert_eq!(
            bounded.chars().count(),
            MAX_ECHOED_RESOURCE_ID_CHARS + 2,
            "an over-long entry must be bounded, got {bounded:?}"
        );
    }
}
