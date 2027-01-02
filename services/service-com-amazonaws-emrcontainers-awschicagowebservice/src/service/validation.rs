// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS the framework's boundary refusal of the values a request carried:
//! the member-constraint half of a request refused before any handler ran, kept here rather
//! than inline so the rule is stated once for every operation.
//!
//! The words are NOT written here: `service_common::validation_message` is the cross-service
//! home for the envelope, the clauses, the member paths and the requirement sentences. This
//! module makes only the choices that belong to a service, and nothing here accepts or
//! refuses anything — every violation handed to [`refusal`] comes from the framework's own
//! walk over the called operation's input schema, so what is ENFORCED is always the model's.
//!
//! THE RULES this service states, each holding for every constrained member of every
//! operation rather than for the members one report happened to cite:
//!
//! * an enumerated type's value set is listed in the order of the hash table the layer in
//!   front of this service holds its admissible values in
//!   (`service_common::validation_message::in_hashed_enum_order`) — ascending bucket of each
//!   value's string hash — which is neither the order the model declares its members in nor
//!   lexicographic. The order belongs to the TYPE, so one enum reads the same way wherever it
//!   is carried: at a scalar member as much as inside a collection's nested set;
//! * a constraint broken by one of a COLLECTION's ELEMENTS is stated once at the COLLECTION
//!   member — no element position and no `member` step in the path — quoting the whole
//!   collection the request carried and nesting the ELEMENT shape's WHOLE declared constraint
//!   set inside `Member must satisfy constraint: [ … ]` ([`element_set`]). The set is the
//!   element shape's own, read off the MODEL, because a violation carries only the constraint
//!   that failed; so a request breaking two of an element's constraints, or carrying two
//!   offending elements, is ONE validation error about one member. A constraint broken by the
//!   collection ITSELF (its `@length`) keeps its own clause and its own path.
//! * a `@pattern` requirement quotes the expression the service PUBLISHES for the member's
//!   shape, which for most of this service's shapes is the expression WITHOUT the whole-value
//!   anchors the model writes around it ([`published_expression`]): the `^` and `$` are how
//!   Smithy turns a find into a whole-string match rather than part of the character grammar,
//!   so what a client lifting the expression out of the message re-validates with is the
//!   expression inside them. The exception is a shape whose own expression ALREADY pinned the
//!   whole value before any wrapping — this service's ARN-valued shapes, each declared with an
//!   `arn:` literal under the pair ([`PUBLISHED_AS_DECLARED`]) — which is published as the
//!   model writes it. Which of the two a shape takes cannot be read off the text, because both
//!   are spelled `^…$`, so it is reference data about the SHAPE and holds for every member
//!   targeting it. The CHECK always ran the model's pattern as written; only the RENDERING
//!   chooses, and it chooses the same way wherever a pattern is quoted: at a reported member as
//!   much as inside a collection's nested element set.
//!
//! Everything else stays exactly as the framework wrote it — the envelope, the member paths,
//! the requirement sentences and the value half of a scalar's clause — and so does the status
//! (400) and the error code (`ValidationException`), which a client branches on.

use std::collections::HashMap;

use aws_smithy_schema::Schema;
use service_common::validation::{list_of_element, unanchored_unless_published_as_declared};
use service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, element_constraint_set, element_set_requirement,
    hashed_enum_order, in_hashed_enum_order, requirement,
};
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The expressions this service publishes exactly as the model declares them, anchors
/// included — every other `@pattern` is published without the whole-value pair
/// ([`published_expression`]).
///
/// Keyed by the EXPRESSION, because what a service publishes belongs to the SHAPE and so
/// holds for every member targeting it: in any operation, in whatever binding carried the
/// value, and inside the constraint set stated at a collection of them.
///
/// Every entry is an ARN-valued shape of this service, each declaring an expression that
/// pins the whole value on its own — the `arn:` literal, the partition, the service, the
/// account and the resource path, in order — so the pair around it is the shape's own
/// spelling rather than the model's wrapping of a character-class run. The shapes, read off
/// the model (`smithy_query(query="shape",shape="IAMRoleArn,KmsKeyArn,RsiArn,ACMCertArn,\
/// SecretsManagerArn,IdentityCenterInstanceARN,EmrIdentityCenterApplicationARN")`), in the
/// order they appear below: the execution and query-engine role ARN, the encryption key
/// ARN, the tagging `resourceArn`, the managed endpoint's certificate ARN, the TLS
/// certificate secret ARN, and the two IAM Identity Center ARNs.
const PUBLISHED_AS_DECLARED: &[&str] = &[
    r"^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$",
    r"^(arn:(aws[a-zA-Z0-9-]*):kms:.+:(\d{12})?:key\/[(0-9a-zA-Z)-?]+|\$\{[a-zA-Z]\w*\})$",
    r"^arn:(aws[a-zA-Z0-9-]*):emr-containers:.+:(\d{12}):/virtualclusters/.+$",
    r"^arn:(aws[a-zA-Z0-9-]*):acm:.+:(\d{12}):certificate/.+$",
    r"^arn:(aws[a-zA-Z0-9-]*):secretsmanager:.+:(\d{12}):secret:[0-9a-zA-Z/_+=.@-]+$",
    r"^arn:(aws[a-zA-Z0-9-]*):sso:::instance/ssoins-[0-9a-zA-Z/\\-_]+$",
    r"^arn:(aws[a-zA-Z0-9-]*):sso:::application/ssoins-[0-9a-zA-Z/\\-_]+/apl-[0-9a-zA-Z/\\-_]+$",
];

/// The expression this service publishes for the shape that declared `regex`: the rendering
/// a `@pattern` requirement quotes, wherever one is quoted.
///
/// The rule and its one exception are [`PUBLISHED_AS_DECLARED`]'s; the rendering itself is
/// the shared one (`service_common::validation::unanchored_unless_published_as_declared`),
/// so an expression whose own branches carry the anchors is kept as declared here on the
/// same reading every service using it keeps it on.
fn published_expression(regex: &str) -> String {
    unanchored_unless_published_as_declared(regex, PUBLISHED_AS_DECLARED)
}

/// Every INPUT shape of this service, as the generated schema statics.
///
/// ALL of them, not the ones one refusal happened to be about: an element constraint set is a
/// property of an input shape, and the refusal does not say which operation it came from, so
/// leaving an operation out would word its collection clauses with only the constraint that
/// failed. Regenerate with `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`, which names exactly
/// these statics; a shape missing from this list is not a wrong clause, only a clause that
/// keeps the framework's per-element wording.
fn input_schemas() -> Vec<&'static Schema> {
    use crate::ops::types as t;
    vec![
        t::CANCEL_JOB_RUN_INPUT_SCHEMA,
        t::CREATE_JOB_TEMPLATE_INPUT_SCHEMA,
        t::CREATE_MANAGED_ENDPOINT_INPUT_SCHEMA,
        t::CREATE_SECURITY_CONFIGURATION_INPUT_SCHEMA,
        t::CREATE_VIRTUAL_CLUSTER_INPUT_SCHEMA,
        t::DELETE_JOB_TEMPLATE_INPUT_SCHEMA,
        t::DELETE_MANAGED_ENDPOINT_INPUT_SCHEMA,
        t::DELETE_SECURITY_CONFIGURATION_INPUT_SCHEMA,
        t::DELETE_VIRTUAL_CLUSTER_INPUT_SCHEMA,
        t::DESCRIBE_JOB_RUN_INPUT_SCHEMA,
        t::DESCRIBE_JOB_TEMPLATE_INPUT_SCHEMA,
        t::DESCRIBE_MANAGED_ENDPOINT_INPUT_SCHEMA,
        t::DESCRIBE_SECURITY_CONFIGURATION_INPUT_SCHEMA,
        t::DESCRIBE_VIRTUAL_CLUSTER_INPUT_SCHEMA,
        t::GET_MANAGED_ENDPOINT_SESSION_CREDENTIALS_INPUT_SCHEMA,
        t::LIST_JOB_RUNS_INPUT_SCHEMA,
        t::LIST_JOB_TEMPLATES_INPUT_SCHEMA,
        t::LIST_MANAGED_ENDPOINTS_INPUT_SCHEMA,
        t::LIST_SECURITY_CONFIGURATIONS_INPUT_SCHEMA,
        t::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        t::LIST_VIRTUAL_CLUSTERS_INPUT_SCHEMA,
        t::START_JOB_RUN_INPUT_SCHEMA,
        t::TAG_RESOURCE_INPUT_SCHEMA,
        t::UNTAG_RESOURCE_INPUT_SCHEMA,
        t::UPDATE_VIRTUAL_CLUSTER_INPUT_SCHEMA,
    ]
}

/// The requirement sentence this service states for one declared constraint.
///
/// The SENTENCE is the framework's own, reached through the shared derivation of it
/// (`service_common::validation_message::requirement`), so a requirement nested inside a
/// collection's set reads exactly like one a reported member gets. Two things are chosen
/// here: the ORDER an enumerated type's values are listed in, and — for the same reason a
/// reported member's is ([`refusal`]) — that a `@pattern` is quoted as the shape that
/// declared it is PUBLISHED ([`published_expression`]).
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::EnumValue(values) => requirement(ViolationKind::EnumValue(
            hashed_enum_order(&values)
                .into_iter()
                .map(str::to_string)
                .collect(),
        )),
        ViolationKind::Pattern(expression) => {
            requirement(ViolationKind::Pattern(published_expression(&expression)))
        }
        other => requirement(other),
    }
}

/// The nested requirement a clause stated at the collection member `collection` carries: the
/// whole set of constraints the ELEMENT shape declares, or `None` when the model declares no
/// single such set for that member.
///
/// The set is read off the MODEL ([`input_schemas`]) because a refusal carries only the
/// constraints that FAILED — a set read off the violation would be missing the ones the value
/// satisfied. Several operations of this service declare a member of the same NAME
/// (`states`, `tagKeys`), so the sets are narrowed to those declaring the constraint the
/// request actually broke: the value was weighed against that constraint, so a set holding it
/// is a set the request was weighed against. `None` where that still leaves two different
/// sets, which keeps the framework's own per-element clause rather than stating a set not
/// known to be true of the request.
fn element_set(collection: &str, broken: &ViolationKind) -> Option<String> {
    let schemas = input_schemas();
    let mut declaring = schemas
        .iter()
        .filter_map(|schema| element_constraint_set(std::slice::from_ref(schema), collection))
        .filter(|declared| declared.contains(broken));
    let set = declaring.next()?;
    if declaring.any(|other| other != set) {
        return None;
    }
    let requirements: Vec<String> = set.into_iter().map(stated_requirement).collect();
    Some(element_set_requirement(&requirements))
}

/// The nested requirement each collection whose ELEMENTS a violation reports gets, keyed by
/// the collection member the clause is stated at.
///
/// Built from the violations as the walk reported them — before an enumerated set is
/// re-ordered — because the constraint a violation carries is what names the element shape
/// the set is read off ([`element_set`]).
fn element_sets(violations: &[Violation]) -> HashMap<String, String> {
    violations
        .iter()
        .filter_map(|violation| {
            let collection = list_of_element(&violation.path)?;
            Some((
                collection.to_string(),
                element_set(collection, &violation.kind)?,
            ))
        })
        .collect()
}

/// How this service states a refusal of the values a request carried, or `None` when there is
/// nothing to state.
///
/// `lists` is every list of scalar elements the REQUEST carried, keyed by the member path the
/// walk reports that list at and already rendered
/// (`service_common::validation::submitted_lists`) — the value the clause stated at a
/// collection member quotes, which no violation carries and only the request can answer. An
/// empty map leaves such a clause with no value at all, which is the fail-safe direction: a
/// clause can never state a collection the caller did not send.
pub(super) fn refusal(
    violations: &[Violation],
    lists: &HashMap<String, String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    let sets = element_sets(violations);
    // Each clause's enumerated set is re-ordered BEFORE the envelope is rendered, so the
    // clause itself — the member path, the echoed value and the requirement's wording — still
    // comes from the one place that writes it.
    let stated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(stated),
        // The expression the shape that declared it is PUBLISHED with (see the module docs).
        published_expression,
        |collection| lists.get(collection).cloned(),
        |collection| sets.get(collection).cloned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, holding `value` — a framework refusal as the
    /// validating walk reports one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// `JobRunState`'s admissible values in the order the MODEL declares them (smithy_query:
    /// shape `JobRunState`), which is the order the framework's walk reports them in.
    fn job_run_states() -> Vec<String> {
        [
            "PENDING",
            "SUBMITTED",
            "RUNNING",
            "FAILED",
            "CANCELLED",
            "CANCEL_PENDING",
            "COMPLETED",
        ]
        .iter()
        .map(|value| (*value).to_string())
        .collect()
    }

    /// The message this service states for `violations`, with no collection to quote.
    fn stated(violations: Vec<Violation>) -> String {
        refusal(&violations, &HashMap::new())
            .expect("a constraint refusal is restated")
            .message
    }

    #[test]
    fn an_element_of_a_collection_is_stated_at_the_collection_member() {
        let message = stated(vec![violation(
            "states.1.member",
            ViolationKind::EnumValue(job_run_states()),
            Some("FINISHED"),
        )]);
        assert!(
            message.starts_with(
                "1 validation error detected: Value at 'states' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must satisfy enum value set: ["
            ),
            "expected the set stated at the collection member, got {message:?}"
        );
        assert!(
            !message.contains("states.1.member"),
            "expected neither the position nor the member step, got {message:?}"
        );
    }

    #[test]
    fn two_offending_elements_of_one_collection_are_one_clause() {
        let message = stated(vec![
            violation(
                "states.1.member",
                ViolationKind::EnumValue(job_run_states()),
                Some("FINISHED"),
            ),
            violation(
                "states.3.member",
                ViolationKind::EnumValue(job_run_states()),
                Some("STARTED"),
            ),
        ]);
        assert!(
            message.starts_with("1 validation error detected: "),
            "expected one clause for one member, got {message:?}"
        );
    }

    /// RULE: a `@pattern` clause quotes the expression the shape that declared it is
    /// PUBLISHED with — the model's text without the whole-value pair, and the text as
    /// declared for the ARN-valued shapes [`PUBLISHED_AS_DECLARED`] names.
    ///
    /// The rows span the forms a `@pattern` of this service's members takes (smithy_query:
    /// shapes `ResourceNameString`, `ResourceIdString`, `ReleaseLabel`,
    /// `ParametricReleaseLabel`, `ClientToken`, `IAMRoleArn`, `KmsKeyArn`,
    /// `ParametricIAMRoleArn`): a pair wrapping a character class, a pair wrapping a grouped
    /// alternation, an expression the model anchors at neither end, an ARN-valued shape on
    /// the list, one of those reached at a member nested inside a structure, and an
    /// expression whose own BRANCH carries the anchors.
    #[test]
    fn a_pattern_clause_quotes_the_published_expression() {
        for (member, declared, quoted) in [
            (
                "name",
                r"^[\.\-_/#A-Za-z0-9]+$",
                r"[\.\-_/#A-Za-z0-9]+",
            ),
            ("virtualClusterId", "^[0-9a-z]+$", "[0-9a-z]+"),
            (
                "releaseLabel",
                r"^[\.\-_/A-Za-z0-9]+$",
                r"[\.\-_/A-Za-z0-9]+",
            ),
            (
                "jobTemplateData.releaseLabel",
                r"^([\.\-_/A-Za-z0-9]+|\$\{[a-zA-Z]\w*\})$",
                r"([\.\-_/A-Za-z0-9]+|\$\{[a-zA-Z]\w*\})",
            ),
            ("clientToken", r"\S", r"\S"),
            (
                "executionRoleArn",
                r"^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$",
                r"^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$",
            ),
            (
                "jobTemplateData.configurationOverrides.monitoringConfiguration.s3MonitoringConfiguration.encryptionKeyArn",
                r"^(arn:(aws[a-zA-Z0-9-]*):kms:.+:(\d{12})?:key\/[(0-9a-zA-Z)-?]+|\$\{[a-zA-Z]\w*\})$",
                r"^(arn:(aws[a-zA-Z0-9-]*):kms:.+:(\d{12})?:key\/[(0-9a-zA-Z)-?]+|\$\{[a-zA-Z]\w*\})$",
            ),
            (
                "jobTemplateData.executionRoleArn",
                r"^(^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$)|([\.\-_\#A-Za-z0-9\$\{\}]+)$",
                r"^(^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$)|([\.\-_\#A-Za-z0-9\$\{\}]+)$",
            ),
        ] {
            let message = stated(vec![violation(
                member,
                ViolationKind::Pattern(declared.to_string()),
                Some("a value the member excludes"),
            )]);
            assert_eq!(
                message,
                format!(
                    "1 validation error detected: Value 'a value the member excludes' at \
                     '{member}' failed to satisfy constraint: Member must satisfy regular \
                     expression pattern: {quoted}"
                ),
                "case {member:?}: expected the pattern quoted as {quoted:?}, got {message:?}"
            );
        }
    }

    #[test]
    fn a_collections_own_length_clause_keeps_its_path_and_states_no_value() {
        let message = stated(vec![violation(
            "states",
            ViolationKind::MaxLength(10),
            Some("11 items"),
        )]);
        assert_eq!(
            message,
            "1 validation error detected: Value at 'states' failed to satisfy constraint: \
             Member must have length less than or equal to 10",
            "expected the collection's own clause at its own path, with no rendering of the \
             collection's size in place of a value",
        );
    }
}
