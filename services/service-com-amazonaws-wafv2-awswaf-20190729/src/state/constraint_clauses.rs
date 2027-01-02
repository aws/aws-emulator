// SPDX-License-Identifier: CC0-1.0

//! How WAF's request validator STATES a member-constraint failure: the order it lists a
//! member's clauses in, the form it reports a `@pattern` in, and the value a clause about
//! a COLLECTION member quotes.
//!
//! The clauses themselves are the framework's — [`Violation::message`] writes each one
//! and `::aws_smithy_schema_server::envelope` wraps them in the
//! `<n> validation errors detected: …` envelope — so nothing about constraint CHECKING
//! or clause WORDING is re-implemented here. What this module owns is the choices
//! the framework leaves open and WAF makes differently:
//!
//! * a member that breaks both its `@pattern` and a `@length` bound has its PATTERN
//!   clause stated first,
//! * a `@pattern` is reported as the FULL-MATCH expression equivalent to the Smithy
//!   partial match, so an unanchored pattern is reported wrapped in `.*`
//!   ([`full_match_pattern`]),
//! * an enumerated member's value set is listed in the order the SERVICE declares
//!   that enum in, which is not always the order the model declares it in
//!   ([`STATED_ENUM_VALUE_ORDER`]), and
//! * a clause names the value of the MEMBER it is stated at, so a clause about a
//!   collection member quotes the COLLECTION the request carried — `[<element>, …]`,
//!   and `[]` for a list with no element — where the framework's walk has no rendering
//!   for one and summarises its size instead (`<n> items`), and a constraint broken by
//!   one of a list's ELEMENTS is stated once AT that list member, with every constraint
//!   the element shape declares in one bracketed set
//!   ([`constraint_envelope_quoting_collections`]).
//!
//! Every one is reached from the reporters this service words a constraint failure
//! through — the boundary walk's refusal goes through them from `crate::service`'s
//! refusal hook and from [`crate::service::constraint_gate`], and a handler's
//! self-applied check goes through [`constraint_envelope`] directly, so a member refused
//! at any of those points reads identically.

use super::*;

use std::collections::HashMap;

use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding, element_constraint_set,
    element_set_requirement, quoting_an_empty_submitted_collection, requirement,
};
use ::smithy_server_runtime::Refusal;

/// The way WAF reports a Smithy `@pattern`: the full-match expression equivalent to
/// Smithy's partial match, with the anchors the model wrote kept.
///
/// A Smithy `@pattern` matches ANYWHERE in the value ("the pattern is not anchored"), so
/// the expression a caller would have to satisfy as a whole match is the pattern with
/// `.*` on either side — and that is the expression WAF's validator advertises, rather
/// than the model's bare text. A side that already carries `.*`, or that is anchored
/// there (`^` / `$`), is left as it is: `.*` before `^` would state an expression no
/// value can satisfy. An expression anchored at BOTH ends that alternates at its top
/// level is stated with that alternation grouped (`^a|b$` as `^(a|b)$`), which is the
/// same expression read as a whole match.
///
/// The rendering itself is the tree's
/// ([`::service_common::validation::whole_value_expression_keeping_anchors`], the shared
/// home every such dialect lives in); this names which of them WAF states.
pub fn full_match_pattern(pattern: &str) -> String {
    ::service_common::validation::whole_value_expression_keeping_anchors(pattern)
}

/// The order WAF's request validator STATES an enum's value set in, for the enums
/// whose stated order is not the order the model declares them in.
///
/// Each entry is one enum's whole value set, written in the order WAF lists it; a
/// violation about a member whose value set is that same set is stated in this
/// order, and every other enum keeps the model's declared order — which is what the
/// recorded messages show for them (`Scope`, declared `CLOUDFRONT, REGIONAL`, is
/// listed `[CLOUDFRONT, REGIONAL]`).
///
/// Recorded behaviour is the only source for a stated order that differs: WAF lists
/// the oversize-handling set as the two inspection DECISIONS first and the value
/// that keeps inspecting last, while the model declares `CONTINUE` first
/// (`smithy_query(query="shape",shape="OversizeHandling")` → `CONTINUE, MATCH,
/// NO_MATCH`) — the order its sibling decision enums are declared in
/// (`smithy_query(query="shape",shape="FallbackBehavior,BodyParsingFallbackBehavior")`
/// → `MATCH, NO_MATCH` and `MATCH, NO_MATCH, EVALUATE_AS_STRING`); it lists a
/// match-scope set as the whole component, then what is held under a key, then the key
/// itself, while the model declares `ALL, KEY, VALUE`
/// (`smithy_query(query="shape",shape="MapMatchScope,JsonMatchScope")`); and it lists
/// the protected-resource kinds neither as the model declares them nor alphabetically
/// (`smithy_query(query="shape",shape="ResourceType")` → `APPLICATION_LOAD_BALANCER,
/// API_GATEWAY, APPSYNC, COGNITO_USER_POOL, APP_RUNNER_SERVICE,
/// VERIFIED_ACCESS_INSTANCE, AMPLIFY, AMPLIFY_GEN_3, ELB_PROXY, AGENTCORE_GATEWAY`); and
/// it lists the pre-parse transformations neither as the model declares them nor
/// alphabetically
/// (`smithy_query(query="shape",shape="PreParseTextTransformationType")` → `NONE,
/// URL_DECODE, URL_DECODE_UNI, COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA,
/// REPLACE_SEMICOLONS_WITH_AMPERSANDS`); it lists the two ways stored request data is
/// protected with the hash first, while the model declares the substitution first
/// (`smithy_query(query="shape",shape="DataProtectionAction")` → `SUBSTITUTION, HASH`); and
/// it lists the body-inspection limits and the protected field types neither as the model
/// declares them nor by size or alphabetically
/// (`smithy_query(query="shape",shape="SizeInspectionLimit,FieldToProtectType")` → `KB_8,
/// KB_16, KB_32, KB_48, KB_64` and `SINGLE_HEADER, SINGLE_COOKIE, SINGLE_QUERY_ARGUMENT,
/// QUERY_STRING, BODY`).
///
/// Keyed by the value SET rather than by the member the violation was found on: an
/// enum is identified by its own values, so every member and every operation that
/// takes the same enum states it the same way — the match-scope order below is the one
/// order stated for the headers, the cookies and the JSON body alike, which declare
/// two enums of that one value set.
const STATED_ENUM_VALUE_ORDER: &[&[&str]] = &[
    &["MATCH", "NO_MATCH", "CONTINUE"],
    &["ALL", "VALUE", "KEY"],
    &["HASH", "SUBSTITUTION"],
    &["KB_64", "KB_32", "KB_48", "KB_16", "KB_8"],
    &[
        "BODY",
        "SINGLE_HEADER",
        "QUERY_STRING",
        "SINGLE_QUERY_ARGUMENT",
        "SINGLE_COOKIE",
    ],
    &[
        "APPLICATION_LOAD_BALANCER",
        "COGNITO_USER_POOL",
        "APP_RUNNER_SERVICE",
        "AGENTCORE_GATEWAY",
        "ELB_PROXY",
        "AMPLIFY",
        "AMPLIFY_GEN_3",
        "VERIFIED_ACCESS_INSTANCE",
        "APPSYNC",
        "API_GATEWAY",
    ],
    &[
        "COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA",
        "REPLACE_SEMICOLONS_WITH_AMPERSANDS",
        "URL_DECODE_UNI",
        "NONE",
        "URL_DECODE",
    ],
];

/// Every structure this service's inputs NEST that declares a collection of constrained
/// scalars, each paired with the member it is HELD UNDER, over which the set a clause
/// states for such a collection's elements is read ([`element_set_at`]).
///
/// A member schema carries its own traits and not the members of the shape it targets, so
/// a collection member nested inside a structure is looked up by its own name in the
/// structure that declares it. The operation's own input answers for every TOP-LEVEL
/// collection member, so only the nesting structures are listed here. Source: the model's
/// own structures, as `src/ops/types/shared_types.rs` renders them —
/// `smithy_query(query="shape",shape="JsonMatchPattern,HeaderMatchPattern,CookieMatchPattern,LoggingConfiguration,ResponseInspectionBodyContains,ResponseInspectionHeader,ResponseInspectionJson,ResponseInspectionStatusCode,ApplicationAttribute,FieldToProtect,GeoMatchStatement,ApiPatternFilter,MonetizationFilter,EventFilter")`
/// lists the collections each declares.
///
/// The HOLDER is what tells two structures apart that declare a member of the SAME name:
/// `Values` is declared by the application attribute (`@length(1..64)` on its element), by
/// the monetization filter (`1..256`) and by the event filter (`1..2048`), so a lookup by
/// the member name alone would state a set that is not true of the request. It is the
/// member the structure is reached through, which the clause's own path carries ahead of
/// the collection ([`holding_member`]) — and a holder more than one of these structures
/// sits under is resolved by the collection's own name, since no two of them declare the
/// same member under one holder except the two filters, whose sets differ and which
/// therefore resolve to nothing ([`element_constraint_set`]).
///
/// A member no shape here declares keeps the framework's own per-element clause, which is
/// the fail-safe direction: a set that is not read off the model is not stated at all.
const NESTED_COLLECTION_SHAPES: &[(&str, &Schema)] = &[
    ("matchPattern", crate::ops::types::JSON_MATCH_PATTERN_SCHEMA),
    ("matchPattern", crate::ops::types::HEADER_MATCH_PATTERN_SCHEMA),
    ("matchPattern", crate::ops::types::COOKIE_MATCH_PATTERN_SCHEMA),
    (
        "loggingConfiguration",
        crate::ops::types::LOGGING_CONFIGURATION_SCHEMA,
    ),
    (
        "bodyContains",
        crate::ops::types::RESPONSE_INSPECTION_BODY_CONTAINS_SCHEMA,
    ),
    (
        "header",
        crate::ops::types::RESPONSE_INSPECTION_HEADER_SCHEMA,
    ),
    ("json", crate::ops::types::RESPONSE_INSPECTION_JSON_SCHEMA),
    (
        "statusCode",
        crate::ops::types::RESPONSE_INSPECTION_STATUS_CODE_SCHEMA,
    ),
    ("attributes", crate::ops::types::APPLICATION_ATTRIBUTE_SCHEMA),
    ("field", crate::ops::types::FIELD_TO_PROTECT_SCHEMA),
    (
        "geoMatchStatement",
        crate::ops::types::GEO_MATCH_STATEMENT_SCHEMA,
    ),
    (
        "apiPatternFilters",
        crate::ops::types::API_PATTERN_FILTER_SCHEMA,
    ),
    ("filters", crate::ops::types::MONETIZATION_FILTER_SCHEMA),
    ("filters", crate::ops::types::EVENT_FILTER_SCHEMA),
];

/// The envelope this service answers for `violations`, in WAF's clause order and with
/// every `@pattern` stated as [`full_match_pattern`] does.
///
/// The envelope and each clause are the framework's own, so a member refused by a
/// handler reads exactly like one refused at the request boundary.
///
/// For the layer that holds the violations and NOT the request they were found in
/// (`Service::override_refusal`): the one collection a clause can quote without reading
/// the request back is the EMPTY one, which the walk's own size summary determines
/// completely ([`quoting_an_empty_submitted_collection`]). Every other collection is
/// quoted by [`constraint_envelope_quoting_collections`], which has the request.
pub fn constraint_envelope(violations: &[Violation]) -> String {
    ::aws_smithy_schema_server::envelope(&stated_clauses(violations))
        .unwrap_or_else(|| "invalid request".to_string())
}

/// [`constraint_envelope`] for the layer that re-read the request: the same clauses, in
/// the same order and the same envelope, with the two halves only the REQUEST can answer
/// stated the way WAF states them.
///
/// `quoted_collection` answers, for the member path a clause is stated at, the collection
/// that member held — the value no violation carries, since the walk checks a
/// collection's own `@length` on the member and has no rendering for the value there.
/// `input_schema` is the served operation's own input, off which the constraint set a
/// clause nests for a collection's ELEMENTS is read ([`element_set_at`]).
///
/// The grouping — a constraint one of a list's elements broke stated ONCE at the list
/// member, with the element shape's whole declared set inside
/// `Member must satisfy constraint: [ … ]` rather than the one constraint that failed at
/// the `<list>.<position>.member` path the walk reports it on — is the tree's shared one
/// ([`aws_validation_refusal_over_elements_stating_quoting_withholding`]), so a clause of
/// that class reads the same in every service that states it. `None` only when there is
/// no violation to state.
pub fn constraint_envelope_quoting_collections(
    violations: &[Violation],
    quoted_collection: impl Fn(&str) -> Option<String>,
    input_schema: &'static Schema,
) -> Option<String> {
    aws_validation_refusal_over_elements_stating_quoting_withholding(
        &Refusal::Invalid(stated_clauses(violations)),
        // The expression is stated by `as_stated` above, which is the one place this
        // service quotes one; nothing is left for the grouping to requote.
        str::to_string,
        quoted_collection,
        // Nothing is withheld: WAF quotes the value of every member it reports, and the
        // walk itself drops a `@sensitive` member's.
        |_| false,
        |collection| element_set_at(input_schema, collection),
    )
    .map(|refused| refused.message)
}

/// The requirement a clause stated AT a collection member nests: every constraint the
/// ELEMENT shape of `collection` declares, each worded as the framework words that
/// constraint and its `@pattern` stated as [`full_match_pattern`] does, inside
/// `Member must satisfy constraint: [ … ]`.
///
/// The set is read off the MODEL and not off the refusal, which carries only the
/// constraints that FAILED: a caller is told what every element of that collection has to
/// satisfy rather than which of its rules one element happened to miss first. The reading
/// is the tree's shared one ([`element_constraint_set`], which also fixes the order the
/// constraints are listed in — the `@length` ceiling, its floor, the numeric bounds, the
/// `@pattern`, then an enumerated value set), over the served operation's own input and
/// the structures that input nests ([`NESTED_COLLECTION_SHAPES`]).
fn element_set_at(input_schema: &'static Schema, collection: &str) -> Option<String> {
    let declared = element_constraint_set(&[input_schema], collection).or_else(|| {
        element_constraint_set(&nesting_shapes(collection), declaring_member(collection))
    })?;
    let stated: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    Some(element_set_requirement(&stated))
}

/// The structures a collection stated at `collection` could be declared by: the ones
/// [`NESTED_COLLECTION_SHAPES`] lists under the member that HOLDS it
/// ([`holding_member`]).
///
/// More than one may come back — three request components hold a `MatchPattern` — and the
/// collection's own name then picks which of them declares it; two that declare the same
/// member with DIFFERENT element constraints resolve to nothing, which is the one safe
/// answer when the clause's path cannot say which of them the request carried
/// ([`element_constraint_set`]).
fn nesting_shapes(collection: &str) -> Vec<&'static Schema> {
    let Some(holder) = holding_member(collection) else {
        return Vec::new();
    };
    NESTED_COLLECTION_SHAPES
        .iter()
        .filter(|(held_under, _)| *held_under == holder)
        .map(|(_, schema)| *schema)
        .collect()
}

/// The member the structure declaring `collection` is itself HELD UNDER: the path's
/// second-to-last DECLARED member, with the positions the validating walk writes for a
/// list's elements dropped — `applicationConfig.attributes.1.member.values` is held under
/// `attributes`, and `loggingConfiguration.logDestinationConfigs` under
/// `loggingConfiguration`.
///
/// `None` for a top-level member, which the operation's own input answers for.
fn holding_member(collection: &str) -> Option<&str> {
    let declared: Vec<&str> = collection
        .split('.')
        .filter(|segment| {
            *segment != "member" && !segment.bytes().all(|byte| byte.is_ascii_digit())
        })
        .collect();
    declared.len().checked_sub(2).map(|holder| declared[holder])
}

/// The name a member is DECLARED under: the last segment of the path a clause states it
/// at, which is how the shape that declares it names it. A top-level member is its own
/// path.
fn declaring_member(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(_outer, member)| member)
}

/// One constraint of an element shape as a clause states it: the framework's own
/// requirement sentence ([`requirement`]), with a `@pattern` stated as
/// [`full_match_pattern`] does — the same expression a clause about the member itself
/// would advertise.
fn stated_requirement(kind: ViolationKind) -> String {
    requirement(match kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(full_match_pattern(&pattern)),
        other => other,
    })
}

/// `violations` as WAF states them: each one's `@pattern` rendered full-match, and the
/// clauses about one member ordered pattern-first.
///
/// The members keep the order the walk found them in — a request is reported member by
/// member, so each member's clauses are grouped at the position its FIRST clause was
/// found at — and only the clauses WITHIN one member are reordered.
fn stated_clauses(violations: &[Violation]) -> Vec<Violation> {
    // The position each member's first clause was found at, so the sort below is one
    // lookup per clause rather than a scan.
    let mut member_order: HashMap<&str, usize> = HashMap::new();
    for (position, violation) in violations.iter().enumerate() {
        member_order.entry(violation.path.as_str()).or_insert(position);
    }
    let mut stated: Vec<(usize, Violation)> = violations
        .iter()
        .map(|violation| {
            (
                member_order
                    .get(violation.path.as_str())
                    .copied()
                    .unwrap_or(usize::MAX),
                as_stated(violation),
            )
        })
        .collect();
    stated.sort_by_key(|(member, violation)| (*member, clause_rank(&violation.kind)));
    stated.into_iter().map(|(_, violation)| violation).collect()
}

/// One violation as WAF states it: a `@pattern` failure reports the full-match
/// expression, an enum failure lists its value set in WAF's own order, a clause about
/// an empty COLLECTION quotes that collection, and every other kind is the framework's
/// unchanged.
fn as_stated(violation: &Violation) -> Violation {
    let stated = match &violation.kind {
        ViolationKind::Pattern(pattern) => Violation {
            kind: ViolationKind::Pattern(full_match_pattern(pattern)),
            ..violation.clone()
        },
        ViolationKind::EnumValue(allowed) => Violation {
            kind: ViolationKind::EnumValue(stated_enum_values(allowed)),
            ..violation.clone()
        },
        _ => violation.clone(),
    };
    // A clause names the value of the member it is stated at, and a collection's is the
    // collection: the walk summarises its size instead (`<n> items`, `<n> entries`),
    // which is text no caller sent. The EMPTY collection is the one that summary
    // determines completely, so it is quoted here whether or not the request is at hand;
    // a collection the request carried elements in is quoted by
    // [`constraint_envelope_quoting_collections`], and this leaves such a clause as the
    // layer that holds the request found it.
    quoting_an_empty_submitted_collection(stated)
}

/// `allowed` in the order WAF lists that enum's values: the stated order the set has
/// one of ([`STATED_ENUM_VALUE_ORDER`]), or the model's own order when it has none.
fn stated_enum_values(allowed: &[String]) -> Vec<String> {
    let stated = STATED_ENUM_VALUE_ORDER.iter().find(|order| {
        order.len() == allowed.len()
            && order
                .iter()
                .all(|value| allowed.iter().any(|declared| declared == value))
    });
    match stated {
        Some(order) => order.iter().map(|value| (*value).to_string()).collect(),
        None => allowed.to_vec(),
    }
}

/// Where a clause about one member falls in WAF's order: its `@pattern` first, then the
/// bounds, in the order the walk found them.
fn clause_rank(kind: &ViolationKind) -> u8 {
    match kind {
        ViolationKind::Pattern(_) => 0,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An unanchored pattern is wrapped on both sides; a side that is anchored, or that
    /// already carries `.*`, is left alone, and an anchored expression that alternates at
    /// its top level is stated with that alternation grouped. The rows are this service's
    /// own patterns
    /// (`smithy_query(query="shape",shape="NextMarker,EntityName,LockToken,JsonPointerPath")`)
    /// plus the two degenerate forms.
    #[test]
    fn a_pattern_is_stated_as_its_full_match_expression() {
        let rows: &[(&str, &str)] = &[
            (r"\S", r".*\S.*"),
            (r"^[\w\-]+$", r"^[\w\-]+$"),
            (r"^[0-9a-f]{8}$", r"^[0-9a-f]{8}$"),
            ("[^0-9]", ".*[^0-9].*"),
            (".*", ".*"),
            ("arn:[^:]*:.*", ".*arn:[^:]*:.*"),
            ("(^a$|b+)", ".*(^a$|b+).*"),
            (
                "^([/])|([/](([^~])|(~[01]))+)$",
                "^(([/])|([/](([^~])|(~[01]))+))$",
            ),
            ("^(a|b)$", "^(a|b)$"),
        ];
        for (pattern, expected) in rows {
            let stated = full_match_pattern(pattern);
            assert_eq!(
                &stated, expected,
                "case {pattern:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// A clause about a COLLECTION member quotes the collection, whichever bound it
    /// broke: the layer that holds no request states the EMPTY one, which the walk's own
    /// size summary determines completely, and never a size.
    #[test]
    fn an_empty_collections_clause_quotes_the_collection() {
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "an empty list at a nested member",
                "defaultAction.block.customResponse.responseHeaders",
                "0 items",
                "[]",
            ),
            (
                "an empty list at a top-level member",
                "addresses",
                "0 items",
                "[]",
            ),
            ("an empty map", "versionsToPublish", "0 entries", "{}"),
        ];
        for (case, path, summarised, quoted) in rows {
            let envelope = constraint_envelope(&[Violation {
                path: (*path).to_string(),
                kind: ViolationKind::MinLength(1),
                value: Some((*summarised).to_string()),
                sensitive: false,
            }]);
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at '{path}' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1"
            );
            assert_eq!(
                envelope, expected,
                "case {case:?}: expected {expected:?}, got {envelope:?}"
            );
        }
    }

    /// A constraint broken by one of a list's ELEMENTS is stated once at the LIST member,
    /// quoting the list the request carried and listing every constraint the element
    /// shape declares — however many elements broke it and however many of its
    /// constraints each broke.
    #[test]
    fn an_element_constraint_is_stated_at_the_list_member_with_the_whole_set() {
        let path = "loggingConfiguration.redactedFields.1.member.jsonBody.matchPattern.\
                    includedPaths";
        let element = format!("{path}.1.member");
        let second = format!("{path}.2.member");
        let quoted = "[/a, bad]";
        let message = constraint_envelope_quoting_collections(
            &[
                Violation {
                    path: element,
                    kind: ViolationKind::MaxLength(512),
                    value: Some("/a".to_string()),
                    sensitive: false,
                },
                Violation {
                    path: second,
                    kind: ViolationKind::Pattern(
                        "^([/])|([/](([^~])|(~[01]))+)$".to_string(),
                    ),
                    value: Some("bad".to_string()),
                    sensitive: false,
                },
            ],
            |collection| (collection == path).then(|| quoted.to_string()),
            crate::ops::types::PUT_LOGGING_CONFIGURATION_INPUT_SCHEMA,
        );
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at '{path}' failed to satisfy \
             constraint: Member must satisfy constraint: [Member must have length less \
             than or equal to 512, Member must have length greater than or equal to 1, \
             Member must satisfy regular expression pattern: \
             ^(([/])|([/](([^~])|(~[01]))+))$]"
        );
        assert_eq!(
            message.as_deref(),
            Some(expected.as_str()),
            "expected {expected:?}, got {message:?}"
        );
    }

    /// The element set a grouped clause nests is read off the structure that DECLARES the
    /// list, found by the member that holds it — so two structures declaring a member of the
    /// same name with different element bounds cannot be confused for one another. The rows
    /// are the three `Values` members this service's shapes declare
    /// (`smithy_query(query="shape",shape="ApplicationAttribute,MonetizationFilter,EventFilter")`):
    /// the application attribute's bounds its element `1..64`, and the two filters, which
    /// sit under one holder and bound theirs `1..256` and `1..2048`, so the clause's path
    /// cannot say which of them the request carried and no set is stated at all.
    #[test]
    fn a_nested_list_takes_the_element_set_of_the_structure_that_declares_it() {
        let rows: &[(&str, &str, &'static Schema, Option<&str>)] = &[
            (
                "an application attribute's values, on the create",
                "applicationConfig.attributes.1.member.values",
                crate::ops::types::CREATE_WEB_ACL_INPUT_SCHEMA,
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 64, Member must have length greater than or equal to 1]",
                ),
            ),
            (
                "an application attribute's values, on the update",
                "applicationConfig.attributes.2.member.values",
                crate::ops::types::UPDATE_WEB_ACL_INPUT_SCHEMA,
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 64, Member must have length greater than or equal to 1]",
                ),
            ),
            (
                "a protected field's keys",
                "dataProtectionConfig.dataProtections.1.member.field.fieldKeys",
                crate::ops::types::CREATE_WEB_ACL_INPUT_SCHEMA,
                Some(
                    "Member must satisfy constraint: [Member must have length less than or \
                     equal to 64, Member must have length greater than or equal to 1, \
                     Member must satisfy regular expression pattern: .*\\S.*]",
                ),
            ),
            (
                "an event filter's values, whose holder two shapes declare",
                "filters.1.member.values",
                crate::ops::types::LIST_EVENTS_INPUT_SCHEMA,
                None,
            ),
        ];
        for (case, collection, input_schema, expected) in rows {
            let stated = element_set_at(input_schema, collection);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// A member that breaks its pattern AND a length bound is reported pattern-first,    /// however the walk found them.
    #[test]
    fn a_members_pattern_clause_is_stated_before_its_bounds() {
        let length = Violation {
            path: "nextMarker".to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        };
        let pattern = Violation {
            path: "nextMarker".to_string(),
            kind: ViolationKind::Pattern(r"\S".to_string()),
            value: Some(String::new()),
            sensitive: false,
        };
        let envelope = constraint_envelope(&[length, pattern]);
        assert_eq!(
            envelope,
            "2 validation errors detected: Value '' at 'nextMarker' failed to satisfy \
             constraint: Member must satisfy regular expression pattern: .*\\S.*; \
             Value '' at 'nextMarker' failed to satisfy constraint: Member must have \
             length greater than or equal to 1",
            "the pattern clause comes first and states the full-match expression"
        );
    }
}
