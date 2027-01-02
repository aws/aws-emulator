// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request the framework refused before any handler ran.
//!
//! # The rule
//!
//! The framework walks the modelled constraints and hands `service.rs` the refusal
//! STRUCTURALLY — one [`Violation`] per offending value, carrying the path it sits at, what it
//! failed and what it held — and leaves the words to the service, because no model records
//! them. Almost every clause this service states is the framework's own, down to the envelope,
//! the member path, the echoed value and the requirement sentence. Three things are this
//! service's, and nothing else about a refusal moves:
//!
//! * the EXPRESSION a `@pattern` clause advertises for a member that holds a CONNECTION ARN is
//!   this service's connection-scoped one ([`CONNECTION_ARN_PATTERN`]) rather than the generic
//!   ARN expression the published model declares for that member, because a connection ARN of
//!   another service's namespace or of another resource kind is not something this surface
//!   accepts — a caller that lifts the advertised expression out of the message and re-applies
//!   it locally must be given the expression the service holds such a member to;
//! * a PAGINATION TOKEN the service READ and could not interpret is refused with one fixed
//!   sentence ([`crate::state::INVALID_PAGINATION_TOKEN_MESSAGE`]) instead of as a constraint
//!   violation of the member it arrived in: the token is the service's own opaque cursor, not a
//!   value the caller authored, so a client that has to decide whether to restart its paging
//!   reads that one sentence and never its own token quoted back. Which values it READS is the
//!   cursor shape's own maximum ([`CURSOR_MAX_LENGTH`]) — one service issues one kind of cursor
//!   — so a value past THAT is stated as the length violation it is, and every constraint of
//!   the member the service applies as the model declares it (the length floor, the expression)
//!   keeps the framework's clause ([`StatedCursor`]);
//! * the REQUIREMENT an enumerated type's clause states, for the one type this service
//!   ADVERTISES in an order of its own ([`PROVIDER_TYPE_ADVERTISED_ORDER`]): the provider
//!   CHOICE (`Member must be one of: [ … ]`, [`ENUM_VALUE_CHOICE_REQUIREMENT`]) rather than
//!   the framework's `Member must satisfy enum value set: [ … ]`, together with the ORDER
//!   those values are restated in. A type this service pins no sequence of keeps the
//!   framework's sentence over the model's own declaration order: the recorded refusals of
//!   this API word the provider choice and the model walk's other enum violations
//!   differently, and the advertised set is what tells the two apart. The sibling
//!   `codeconnections` surface of this one service states the provider sentence the same way.
//!
//! Nothing here is keyed to an operation or to one request: each rule is applied to whatever
//! violation the walk produces, so it holds for every member of its class on every operation of
//! this service — the `ConnectionArn` of `GetConnection`, `DeleteConnection`,
//! `CreateRepositoryLink` and `UpdateRepositoryLink`; the `NextToken` of every paginated
//! listing; a `CreateConnection`'s or a `CreateHost`'s `ProviderType`, a `ListConnections`'
//! `ProviderTypeFilter`, a `GetRepositorySyncStatus`' `SyncType` alike.

use ::service_common::validation_message;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error code this service answers an input-constraint violation with.
///
/// This service's model declares no `ValidationException` of its own
/// (`smithy_query(query="digest")` lists none among its errors), so the code is the synthetic
/// `smithy.framework#ValidationException` the framework already names for a boundary refusal —
/// restated because `override_refusal` replaces code and message TOGETHER, and matching
/// `crate::scaffolded::Scaffolded::validation`, which is how a handler of this crate answers the
/// same refusal class.
pub(crate) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression this service holds a connection ARN to, as it ADVERTISES it: this API's
/// namespace (the legacy `codestar-connections` or the current `codeconnections`), a region, a
/// 12-digit account and a `connection/<id>` resource.
///
/// Written WITHOUT the `^` / `$` pair a Smithy `@pattern` is spelled with, because that is the
/// form a clause quotes. The published model targets every connection-ARN member of this
/// service at `ConnectionArn`, whose own `@pattern` is the GENERIC
/// `^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$` (`smithy_query(query="shape",
/// shape="ConnectionArn")`) — an expression that admits any ARN of any service — so a clause
/// that quoted it would tell a caller that an ARN this surface does not serve is acceptable
/// there. The partition branch (`aws(-[\w]+)*`), the region and account bounds and the
/// `connection/<id>` resource are the model's own; the namespace alternation is the one the
/// model's `HostArn` pattern spells for this API, under both the name it was published as and
/// the one it was renamed to.
///
/// What a member ADMITS is unchanged and stays the model's: the framework's walk refuses what
/// the declared `@pattern` refuses, and this only decides what the refusal SAYS the service
/// accepts. The connection readers of this crate resolve every ARN their model admits and
/// answer this service's absence sentence for one that resolves to nothing
/// ([`crate::state::CONNECTION_NOT_FOUND_MESSAGE`]).
pub(crate) const CONNECTION_ARN_PATTERN: &str = r"arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+";

/// The path the framework reports a connection-ARN member at.
///
/// Every member of this service that names a connection by ARN is modelled `ConnectionArn`, and
/// the walk spells a member path in lowerCamel, so this is that one spelling — pinned against
/// the framework's own speller by the test below rather than trusted as a literal.
const CONNECTION_ARN_MEMBER: &str = "connectionArn";

/// The path the framework reports a pagination cursor at.
///
/// Every paginated listing of this service names its cursor `NextToken`
/// (`smithy_query(query="operation")` on `ListConnections`, `ListHosts`,
/// `ListRepositoryLinks` and `ListSyncConfigurations`), spelled in lowerCamel by the walk —
/// pinned by the test below rather than trusted as a literal.
const PAGINATION_TOKEN_MEMBER: &str = "nextToken";

/// The members of its `ProviderType` value set this service ADVERTISES, in the order it
/// advertises them in.
///
/// The sequence inside the brackets is FIXED TEXT of the refusal rather than a rendering of the
/// model: this service states these members in this order, which is not the order the model
/// declares them in (`smithy_query(query="shape", shape="ProviderType")` gives `Bitbucket,
/// GitHub, GitHubEnterpriseServer, GitLab, GitLabSelfManaged`). A caller that reads the
/// bracketed list back to offer a user the values it may send has to be given the list the
/// service states, so the list is stated here beside the wording rather than taken from the
/// shape's declaration.
///
/// What a member ADMITS is still the model's: a value the shipped enum does not declare is
/// refused by the boundary walk before any handler runs, and this only decides the order the
/// refusal RESTATES the set in. It is matched on the value SET — every member targeting the
/// type (a `ProviderType`, a `ProviderTypeFilter`, a provider named on any operation of this
/// service) advertises one sequence — and a type whose declared set ever stops being exactly
/// these values falls back to the order the walk reports, rather than advertising a value the
/// same request would be refused for.
const PROVIDER_TYPE_ADVERTISED_ORDER: &[&str] = &[
    "GitLab",
    "GitHub",
    "GitLabSelfManaged",
    "GitHubEnterpriseServer",
    "Bitbucket",
];

/// Every value set this service advertises in an order of its own, as the shared reading of that
/// choice takes them: the values the MODEL declares beside the values this service states, in the
/// order it states them.
///
/// A set that is not listed here is advertised in the order the walk reports it, which is the
/// model's declaration order.
const ADVERTISED_ENUM_VALUE_SETS: &validation_message::StatedEnumValueSets<'static> = &[(
    crate::ops::types::PROVIDER_TYPE_VALUES,
    PROVIDER_TYPE_ADVERTISED_ORDER,
)];

/// Whether `path` names a member that holds a connection ARN — the LAST segment of the path, so
/// a connection ARN nested inside a structure or a collection is recognised too.
fn names_a_connection_arn(path: &str) -> bool {
    path.split('.').next_back() == Some(CONNECTION_ARN_MEMBER)
}

/// Whether `path` names a pagination cursor, read the same way.
fn names_a_pagination_token(path: &str) -> bool {
    path.split('.').next_back() == Some(PAGINATION_TOKEN_MEMBER)
}

/// The longest pagination cursor this service accepts at all.
///
/// The maximum the CURSOR SHAPE of this model declares (`smithy_query(query="shape",
/// shape="SharpNextToken")` gives `@length` 1..2048 — the shape this same model targets the
/// repository-link listing's cursor at), and not the narrower 1,024 the older `NextToken`
/// shape declares for the connection and host listings: one service issues one kind of cursor,
/// so what it accepts in a cursor member is one length, and the longer of the two is what its
/// recorded refusals show it reading a cursor up to.
const CURSOR_MAX_LENGTH: i64 = 2048;

/// What this service makes of the pagination cursor `violation` reports.
enum StatedCursor {
    /// A cursor the service READ and could not interpret: the member's own published length
    /// ceiling refused it, which is the one constraint of a cursor member this service does
    /// not apply as the model declares it — it reads a cursor up to [`CURSOR_MAX_LENGTH`] —
    /// so the value reached the cursor reader and came back as no cursor of this service's.
    /// A caller's remedy is to restart its paging, not to shorten a value it did not author,
    /// so that is what the refusal says.
    Uninterpretable,
    /// A cursor longer than this service accepts at all ([`CURSOR_MAX_LENGTH`]): there is
    /// nothing to interpret, so the clause states that maximum.
    PastTheCursorMaximum,
    /// A constraint of the cursor member this service APPLIES as the model declares it — the
    /// length floor, the expression — which is stated as the constraint violation it is, in
    /// the framework's own words.
    AsTheModelDeclaresIt,
}

/// How this service states the cursor `violation` reports, or `None` when it reports no
/// cursor.
fn stated_cursor(violation: &Violation) -> Option<StatedCursor> {
    if !names_a_pagination_token(&violation.path) {
        return None;
    }
    let length = violation
        .value
        .as_deref()
        .map_or(0, |value| value.chars().count());
    Some(match violation.kind {
        ViolationKind::MaxLength(_) => {
            if i64::try_from(length).is_ok_and(|length| length > CURSOR_MAX_LENGTH) {
                StatedCursor::PastTheCursorMaximum
            } else {
                StatedCursor::Uninterpretable
            }
        }
        _ => StatedCursor::AsTheModelDeclaresIt,
    })
}

/// `violation` as this service states it: the walk's own violation with the one half this
/// service owns replaced.
///
/// For a `@pattern` on a connection-ARN member that is the EXPRESSION the clause quotes, and for
/// a value outside an enumerated type's set the ORDER the set is restated in. The clause itself,
/// the member path, the echoed value and the requirement sentence are never spelled here: they
/// come from the violation's own rendering, so a clause of this service reads as every other
/// clause of the tree does.
fn stated(violation: &Violation) -> Violation {
    if matches!(violation.kind, ViolationKind::Pattern(_)) && names_a_connection_arn(&violation.path)
    {
        return Violation {
            kind: ViolationKind::Pattern(CONNECTION_ARN_PATTERN.to_string()),
            ..violation.clone()
        };
    }
    // The set is restated in the order this service advertises it, which is the shared reading
    // of that choice; a violation of any other class comes back unchanged.
    validation_message::in_stated_enum_order(violation, ADVERTISED_ENUM_VALUE_SETS)
}

/// The REQUIREMENT this service states for a value outside the enumerated type it ADVERTISES,
/// up to the bracketed values themselves.
///
/// The framework states that class as `Member must satisfy enum value set: [ … ]`, which is
/// what this service's other enumerated types read; the PROVIDER choice reads the sentence
/// here instead, over the same set, under both the name this API was published as and the one
/// it was renamed to — the sibling
/// `service-com-amazonaws-codeconnections-codeconnections-20231201` crate of this one service
/// states this very sentence. Only the requirement HALF of the clause is this service's: the
/// member path, the echoed value and the `failed to satisfy constraint` marker around it stay
/// the framework's.
const ENUM_VALUE_CHOICE_REQUIREMENT: &str = "Member must be one of: ";

/// Whether `violation` reports a value outside a set this service ADVERTISES — asked of the
/// violation as the WALK reported it, before [`stated`] restates the set, because that is
/// where the service's own sequence is recognised.
fn states_the_advertised_choice(violation: &Violation) -> bool {
    let ViolationKind::EnumValue(declared) = &violation.kind else {
        return false;
    };
    validation_message::stated_enum_value_set(declared, ADVERTISED_ENUM_VALUE_SETS).is_some()
}

/// `violation`'s framework clause with its enumerated requirement restated as
/// [`ENUM_VALUE_CHOICE_REQUIREMENT`] over the values the violation carries, and `None` for
/// every other constraint class.
///
/// The opening half is lifted off the framework's own clause rather than respelled, so a value
/// the walk WITHHELD stays withheld and the punctuation keeps coming from the one place that
/// writes it; `None` as well when that clause does not end in the requirement this would
/// replace, which leaves the framework's clause whole.
fn enum_value_choice_clause(violation: &Violation) -> Option<String> {
    let ViolationKind::EnumValue(advertised) = &violation.kind else {
        return None;
    };
    let framework = validation_message::requirement(violation.kind.clone());
    let opening = violation.message().strip_suffix(&framework)?.to_string();
    Some(format!(
        "{opening}{ENUM_VALUE_CHOICE_REQUIREMENT}[{}]",
        advertised.join(", ")
    ))
}

/// One violation as a clause of the envelope.
fn clause(violation: &Violation) -> String {
    let stated = stated(violation);
    if states_the_advertised_choice(violation) {
        if let Some(choice) = enum_value_choice_clause(&stated) {
            return choice;
        }
    }
    stated.message()
}

/// Whether this service states `violation` any differently from the framework — the classes the
/// module docs list. A refusal naming none of them is left to the framework's own wording rather
/// than re-rendered identically.
fn is_this_services_own(violation: &Violation) -> bool {
    match violation.kind {
        ViolationKind::EnumValue(_) => true,
        ViolationKind::Pattern(_) => names_a_connection_arn(&violation.path),
        _ => false,
    }
}

/// The clause this service words ITSELF for `violation`, and `None` for one the framework's own
/// clause states — the same two classes [`refused`] restates, asked one violation at a time.
///
/// For the layer that states a whole refusal where the REQUEST is still in hand
/// ([`super::applied_patterns`]): that layer has clauses this seam cannot state (a collection's,
/// which quotes the collection a member held) and has to word every OTHER clause exactly as this
/// seam words it, so it asks here rather than growing a second wording of the same two classes.
pub(crate) fn stated_clause(violation: &Violation) -> Option<String> {
    is_this_services_own(violation).then(|| clause(violation))
}

/// The `ValidationException` message for a refused request: AWS's envelope
/// (`N validation error(s) detected: `) over one clause per violation, in the order the walk
/// found them — the framework's own envelope, joined by the shared reading of it.
fn envelope(violations: &[Violation]) -> Option<String> {
    let clauses: Vec<String> = violations.iter().map(clause).collect();
    validation_message::envelope_over(&clauses)
}

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// Only an input-constraint refusal is reworded: an authentication refusal is a different
/// failure with a different code and status, nothing about which is this service's to word.
///
/// A refusal that names a pagination cursor is answered about the CURSOR alone, ahead of any
/// other clause: a listing cannot be served at all once the cursor it was asked to resume from
/// cannot be read, and this seam is handed the violations without the operation they came from,
/// so what it states is the one thing every surface of this service states for such a cursor —
/// the invalid-token sentence for one it read and could not interpret, and the cursor maximum
/// for one longer than it reads at all.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if let Some((violation, cursor)) = violations
        .iter()
        .find_map(|violation| stated_cursor(violation).map(|cursor| (violation, cursor)))
    {
        match cursor {
            StatedCursor::Uninterpretable => {
                return Some(Refused {
                    code: VALIDATION_EXCEPTION.to_string(),
                    message: crate::state::INVALID_PAGINATION_TOKEN_MESSAGE.to_string(),
                })
            }
            StatedCursor::PastTheCursorMaximum => {
                // The framework's own clause, over the maximum this service accepts a cursor
                // up to rather than the narrower one the member's own shape declares.
                let stated = Violation {
                    kind: ViolationKind::MaxLength(CURSOR_MAX_LENGTH),
                    ..violation.clone()
                };
                return Some(Refused {
                    code: VALIDATION_EXCEPTION.to_string(),
                    message: validation_message::envelope_over(&[stated.message()])?,
                });
            }
            // Nothing about such a value is this service's: it falls through to the clauses
            // below, which are the framework's unless some other violation of the refusal is
            // one this service states.
            StatedCursor::AsTheModelDeclaresIt => {}
        }
    }
    if !violations.iter().any(is_this_services_own) {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: envelope(violations)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each member path this module keys a rule to is the framework's own spelling of the
    /// model's member name, not a literal that can drift from it.
    #[test]
    fn every_keyed_member_is_spelled_as_the_framework_spells_it() {
        for (member, keyed) in [
            ("ConnectionArn", CONNECTION_ARN_MEMBER),
            ("NextToken", PAGINATION_TOKEN_MEMBER),
        ] {
            let spelled = ::aws_smithy_schema_server::constraints::path::member(member);
            assert_eq!(
                spelled, keyed,
                "case {member:?}: expected the framework's spelling {spelled:?}, got {keyed:?}"
            );
        }
    }

    /// Every value this service advertises for a type is one that type DECLARES, so no clause
    /// offers a caller a value the same request would be refused for.
    #[test]
    fn every_advertised_value_is_one_the_model_declares() {
        for value in PROVIDER_TYPE_ADVERTISED_ORDER {
            assert!(
                crate::ops::types::PROVIDER_TYPE_VALUES.contains(value),
                "case {value:?}: expected an advertised value the model declares, it declares \
                 {:?}",
                crate::ops::types::PROVIDER_TYPE_VALUES
            );
        }
        assert_eq!(
            PROVIDER_TYPE_ADVERTISED_ORDER.len(),
            crate::ops::types::PROVIDER_TYPE_VALUES.len(),
            "expected every declared provider to be advertised, got {:?} against {:?}",
            PROVIDER_TYPE_ADVERTISED_ORDER,
            crate::ops::types::PROVIDER_TYPE_VALUES
        );
    }

    /// A value set this service advertises in a sequence of its own is stated as that sequence,
    /// and any other set in the order the walk reports it. The rows differ in the set the walk
    /// reports: the type's own, one missing a value the sequence states, one carrying a value the
    /// sequence does not, and a set no sequence claims.
    #[test]
    fn an_advertised_value_set_is_stated_as_this_service_states_it() {
        let rows: [(&str, &[&str], &[&str]); 4] = [
            (
                "ProviderType, which this service advertises in an order of its own",
                crate::ops::types::PROVIDER_TYPE_VALUES,
                PROVIDER_TYPE_ADVERTISED_ORDER,
            ),
            (
                "a set missing one value the sequence states, which keeps the walk's order",
                &["Bitbucket", "GitHub"],
                &["Bitbucket", "GitHub"],
            ),
            (
                "a set carrying a value the sequence does not, which keeps the walk's order too",
                &[
                    "Bitbucket",
                    "GitHub",
                    "GitHubEnterpriseServer",
                    "GitLab",
                    "GitLabSelfManaged",
                    "AzureDevOps",
                ],
                &[
                    "Bitbucket",
                    "GitHub",
                    "GitHubEnterpriseServer",
                    "GitLab",
                    "GitLabSelfManaged",
                    "AzureDevOps",
                ],
            ),
            (
                "a set this service pins no order of",
                &["ACTIVE", "RESOLVED"],
                &["ACTIVE", "RESOLVED"],
            ),
        ];
        for (case, reported, expected) in rows {
            let violation = Violation {
                path: "providerType".to_string(),
                kind: ViolationKind::EnumValue(
                    reported.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("NotARealProvider".to_string()),
                sensitive: false,
            };
            let ViolationKind::EnumValue(actual) = &stated(&violation).kind else {
                panic!("case {case:?}: expected an enum violation to stay one")
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The clause for a value outside an enumerated set names the value, the member path the walk
    /// spelled and this service's own enum requirement over the values as it restates them; a
    /// clause of any other class is the framework's, unchanged. The rows differ in the
    /// constraint class, in whether the value is withheld and in how many clauses the envelope
    /// carries.
    #[test]
    fn an_enum_clause_states_this_services_requirement_over_the_advertised_values() {
        let enum_violation = Violation {
            path: "providerType".to_string(),
            kind: ViolationKind::EnumValue(
                crate::ops::types::PROVIDER_TYPE_VALUES
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            value: Some("NotARealProvider".to_string()),
            sensitive: false,
        };
        let length_violation = Violation {
            path: "connectionName".to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        };
        // A type this service pins no sequence of: the one value `SyncConfigurationType`
        // declares (`smithy_query(query="shape", shape="SyncConfigurationType")`).
        let unadvertised_violation = Violation {
            path: "syncType".to_string(),
            kind: ViolationKind::EnumValue(vec!["CFN_STACK_SYNC".to_string()]),
            value: Some("NOT_A_SYNC_TYPE".to_string()),
            sensitive: false,
        };
        let rows: [(&str, Vec<Violation>, Option<String>); 6] = [
            (
                "a provider outside the value set",
                vec![enum_violation.clone()],
                Some(
                    "1 validation error detected: Value 'NotARealProvider' at 'providerType' \
                     failed to satisfy constraint: Member must be one of: [GitLab, \
                     GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]"
                        .to_string(),
                ),
            ),
            (
                "the value withheld as a sensitive member's is, which states no value at all",
                vec![Violation {
                    value: None,
                    sensitive: true,
                    ..enum_violation.clone()
                }],
                Some(
                    "1 validation error detected: Value at 'providerType' failed to satisfy \
                     constraint: Member must be one of: [GitLab, GitHub, \
                     GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]"
                        .to_string(),
                ),
            ),
            (
                "a length violation beside it, stated as the framework states it",
                vec![length_violation.clone(), enum_violation.clone()],
                Some(format!(
                    "2 validation errors detected: {}; Value 'NotARealProvider' at \
                     'providerType' failed to satisfy constraint: Member must be one of: \
                     [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]",
                    length_violation.message()
                )),
            ),
            (
                "a refusal naming no class of this service's at all, which it does not reword",
                vec![length_violation.clone()],
                None,
            ),
            (
                "a value outside a type this service advertises no sequence of, which keeps the \
                 framework's own enum sentence",
                vec![unadvertised_violation.clone()],
                Some(
                    "1 validation error detected: Value 'NOT_A_SYNC_TYPE' at 'syncType' failed \
                     to satisfy constraint: Member must satisfy enum value set: [CFN_STACK_SYNC]"
                        .to_string(),
                ),
            ),
            (
                "the advertised choice beside a sentence this service does not reword",
                vec![unadvertised_violation.clone(), enum_violation.clone()],
                Some(format!(
                    "2 validation errors detected: {}; Value 'NotARealProvider' at \
                     'providerType' failed to satisfy constraint: Member must be one of: \
                     [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]",
                    unadvertised_violation.message()
                )),
            ),
        ];
        for (case, violations, expected) in rows {
            let actual = refused(&Refusal::Invalid(violations)).map(|refused| {
                assert_eq!(
                    refused.code, VALIDATION_EXCEPTION,
                    "case {case:?}: expected the code {VALIDATION_EXCEPTION:?}, got {:?}",
                    refused.code
                );
                refused.message
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A `@pattern` clause about a member holding a connection ARN advertises this service's
    /// connection-scoped expression, and one about any other member the expression the model
    /// declares for it. The rows differ in the member the walk reported and in the pattern it
    /// carried.
    #[test]
    fn a_connection_arn_clause_advertises_this_services_expression() {
        // The generic expression the published model declares for `ConnectionArn`, and the
        // `HostArn` one beside it (`smithy_query(query="shape", shape="ConnectionArn,HostArn")`).
        let modelled_connection_arn = r"^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$";
        let modelled_host_arn = r"^arn:aws(-[\w]+)*:codestar-connections:.+:[0-9]{12}:host\/.+$";
        let rows: [(&str, &str, &str, &str); 4] = [
            (
                "the connection ARN member itself",
                "connectionArn",
                modelled_connection_arn,
                CONNECTION_ARN_PATTERN,
            ),
            (
                "a connection ARN nested under another member",
                "repositoryLinkInfo.connectionArn",
                modelled_connection_arn,
                CONNECTION_ARN_PATTERN,
            ),
            (
                "a host ARN, whose expression is the model's own",
                "hostArn",
                modelled_host_arn,
                modelled_host_arn,
            ),
            (
                "a member whose name only ends in the same word",
                "notAConnectionArn",
                modelled_connection_arn,
                modelled_connection_arn,
            ),
        ];
        for (case, path, modelled, advertised) in rows {
            let violation = Violation {
                path: path.to_string(),
                kind: ViolationKind::Pattern(modelled.to_string()),
                value: Some("arn:aws:codestar-connections:us-west-2:1234:connection/x".to_string()),
                sensitive: false,
            };
            let actual = refused(&Refusal::Invalid(vec![violation.clone()]))
                .map(|refused| refused.message)
                // A member this service states no expression of its own for keeps the
                // framework's whole wording, which is the clause the violation renders.
                .unwrap_or_else(|| {
                    validation_message::envelope_over(&[violation.message()])
                        .expect("one clause renders one envelope")
                });
            let expected = format!(
                "1 validation error detected: Value \
                 'arn:aws:codestar-connections:us-west-2:1234:connection/x' at '{path}' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: {advertised}"
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A refusal that names a pagination cursor the service read and could not interpret is
    /// the invalid-token sentence, whatever else the request got wrong — and the token is never
    /// quoted back. The rows differ in the size of the token and in what else the refusal
    /// carried.
    #[test]
    fn an_unusable_pagination_token_is_the_invalid_token_sentence() {
        let over_long = "A".repeat(2048);
        let rows: [(&str, Vec<Violation>); 3] = [
            (
                "a token past the member's own modelled length maximum",
                vec![Violation {
                    path: "nextToken".to_string(),
                    kind: ViolationKind::MaxLength(1024),
                    value: Some(over_long.clone()),
                    sensitive: false,
                }],
            ),
            (
                "the same token one page deeper in a nested member path",
                vec![Violation {
                    path: "listing.nextToken".to_string(),
                    kind: ViolationKind::MaxLength(1024),
                    value: Some(over_long.clone()),
                    sensitive: false,
                }],
            ),
            (
                "a page size refused beside the token",
                vec![
                    Violation {
                        path: "maxResults".to_string(),
                        kind: ViolationKind::MaxValue("100".to_string()),
                        value: Some("101".to_string()),
                        sensitive: false,
                    },
                    Violation {
                        path: "nextToken".to_string(),
                        kind: ViolationKind::MaxLength(1024),
                        value: Some(over_long.clone()),
                        sensitive: false,
                    },
                ],
            ),
        ];
        for (case, violations) in rows {
            let actual = refused(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: expected the refusal to be reworded"));
            assert_eq!(
                (actual.code.as_str(), actual.message.as_str()),
                (
                    VALIDATION_EXCEPTION,
                    crate::state::INVALID_PAGINATION_TOKEN_MESSAGE
                ),
                "case {case:?}: wrong refusal, got {actual:?}"
            );
            assert!(
                !actual.message.contains(over_long.as_str()),
                "case {case:?}: the token must not be quoted back, got {:?}",
                actual.message
            );
        }
    }

    /// A constraint of a cursor member this service applies as the model declares it keeps the
    /// framework's own clause rather than being stated as an unusable token. The rows are the
    /// two such constraints the cursor shape declares.
    #[test]
    fn an_applied_cursor_constraint_keeps_the_frameworks_clause() {
        let rows: [(&str, ViolationKind, &str); 2] = [
            (
                "below the modelled length floor, which is no cursor at all",
                ViolationKind::MinLength(1),
                "",
            ),
            (
                "outside the modelled expression",
                ViolationKind::Pattern("^.*$".to_string()),
                "page\ntwo",
            ),
        ];
        for (case, kind, value) in rows {
            let actual = refused(&Refusal::Invalid(vec![Violation {
                path: "nextToken".to_string(),
                kind,
                value: Some(value.to_string()),
                sensitive: false,
            }]));
            assert!(
                actual.is_none(),
                "case {case:?}: expected the framework's own clause, got {actual:?}"
            );
        }
    }

    /// A cursor longer than this service accepts at all is stated as the length violation it
    /// is, over the cursor maximum rather than the narrower one the member's own shape
    /// declares. The rows differ in how far past that maximum the value is; the row AT the
    /// maximum is a cursor the service read and could not interpret.
    #[test]
    fn a_token_past_the_cursor_maximum_states_that_maximum() {
        let rows: [(&str, usize, Option<String>); 3] = [
            (
                "at the cursor maximum, which the service reads and cannot interpret",
                2048,
                None,
            ),
            ("one character past it", 2049, Some("2049".to_string())),
            ("far past it", 8192, Some("8192".to_string())),
        ];
        for (case, length, past) in rows {
            let value = "A".repeat(length);
            let actual = refused(&Refusal::Invalid(vec![Violation {
                path: "nextToken".to_string(),
                // The member's own modelled ceiling, which is what the walk reports.
                kind: ViolationKind::MaxLength(1024),
                value: Some(value.clone()),
                sensitive: false,
            }]))
            .unwrap_or_else(|| panic!("case {case:?}: expected the refusal to be reworded"));
            let expected = match past {
                None => crate::state::INVALID_PAGINATION_TOKEN_MESSAGE.to_string(),
                Some(_) => format!(
                    "1 validation error detected: Value '{value}' at 'nextToken' failed to \
                     satisfy constraint: Member must have length less than or equal to \
                     {CURSOR_MAX_LENGTH}"
                ),
            };
            assert_eq!(
                actual.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                actual.message
            );
        }
    }

    /// An authentication refusal is none of this service's wording.
    #[test]
    fn an_authentication_refusal_keeps_the_frameworks_wording() {
        let actual = refused(&Refusal::Unauthenticated);
        assert!(
            actual.is_none(),
            "expected an authentication refusal to be left alone, got {actual:?}"
        );
    }
}
