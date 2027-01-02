// SPDX-License-Identifier: CC0-1.0

//! The `AssociationConfig` a saved web ACL carries: WHICH kinds of protected resource it
//! may key a setting by, and how much of a request body each of them forwards.
//!
//! `AssociationConfig$RequestBody` "customizes the maximum size of the request body that
//! your protected … resources forward to WAF for inspection", keyed by
//! `AssociatedResourceType`, and `AssociationConfig$ChallengeJavascriptSdkInjection`
//! names the distributions that insert the challenge SDK, keyed the same way. Both
//! settings therefore name RESOURCE TYPES, while the web ACL itself lives in ONE
//! namespace: `Scope` `CLOUDFRONT` is "for a global resource type, such as a Amazon
//! CloudFront distribution" and `REGIONAL` for the regional ones. A web ACL can only ever
//! be put in front of the resource types its own namespace covers, so a setting keyed for
//! a type outside that namespace configures a limit that can never apply — which is why a
//! save naming one is refused rather than stored ([`association_config_refusal`]), and why
//! the limit the data plane applies is read under the type of the resource the request
//! arrived at ([`associated_resource_type`]).

use super::*;
use crate::ops::types::{
    AssociationConfig, ManagedRuleGroupConfig, RequestBodyAssociatedResourceTypeConfig,
};

/// The `AssociatedResourceType` of an Amazon CloudFront distribution
/// (`smithy_query(query="shape",shape="AssociatedResourceType")` declares `CLOUDFRONT`),
/// which is the ONE resource type the global namespace covers.
pub const RESOURCE_TYPE_CLOUDFRONT: &str = "CLOUDFRONT";

/// The `InspectionLevel` at which the Bot Control managed rule group QUALIFIES a web ACL
/// for challenge SDK injection.
///
/// `AWSManagedRulesBotControlRuleSet$InspectionLevel` declares two levels
/// (`smithy_query(query="shape",shape="InspectionLevel")`), and the targeted one
/// "includes all common level rules and adds rules with more advanced inspection" —
/// which is the inspection the injected SDK's challenge serves.
pub const INSPECTION_LEVEL_TARGETED: &str = "TARGETED";

/// The sentence WAF answers a save that asks for challenge SDK injection without a
/// managed rule group that qualifies the web ACL for it.
///
/// Fixed text in full, with no part taken from the request: what is wrong is a rule the
/// saved document does not carry, so there is no value to echo — WAF states the
/// requirement and both ways a save can break it instead, as the member's own
/// documentation states them
/// (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`:
/// "your web ACL must also contain at least one of the following qualifying managed rule
/// groups… if you remove the last qualifying managed rule group from the web ACL, or lower
/// the WAF Bot Control inspection level from `TARGETED` to `COMMON`, you must remove this
/// setting in the same update. Otherwise, WAF rejects the update"). It is the modelled
/// `WAFInvalidOperationException` ("the operation isn't valid"), the refusal for a call the
/// configuration cannot support, rather than a bad-parameter one: every member the request
/// carries is well formed on its own.
pub const CHALLENGE_SDK_INJECTION_UNQUALIFIED_MESSAGE: &str =
    "ChallengeJavascriptSdkInjection requires at least one qualifying managed rule group \
     in the web ACL: AWSManagedRulesBotControlRuleSet with the inspection level set to \
     TARGETED, AWSManagedRulesATPRuleSet, or AWSManagedRulesACFPRuleSet. Remove this \
     setting in the same update that removes the last qualifying managed rule group from \
     the web ACL, or that lowers the WAF Bot Control inspection level from TARGETED to \
     COMMON: WAF rejects an update removing the last qualifying managed rule group or \
     lowering its InspectionLevel.";

/// `WAFInvalidOperationException` as WAF returns it for such a save: nothing but
/// [`CHALLENGE_SDK_INJECTION_UNQUALIFIED_MESSAGE`].
pub fn challenge_sdk_injection_unqualified_exception() -> WAFInvalidOperationException {
    WAFInvalidOperationException {
        message: Some(CHALLENGE_SDK_INJECTION_UNQUALIFIED_MESSAGE.to_string()),
    }
}

/// Whether one `ManagedRuleGroupConfig` puts a QUALIFYING managed rule group in force.
///
/// The three the member's own documentation lists: "the WAF Bot Control managed rule group
/// `AWSManagedRulesBotControlRuleSet`, with the inspection level set to `TARGETED`"
/// ("WAF Bot Control qualifies only at the `TARGETED` inspection level, not at `COMMON`"),
/// "the WAF Fraud Control account takeover prevention (ATP) managed rule group
/// `AWSManagedRulesATPRuleSet`" and "the WAF Fraud Control account creation fraud
/// prevention (ACFP) managed rule group `AWSManagedRulesACFPRuleSet`". Each of them is a
/// group whose own configuration is what puts it in force, which is why the configuration
/// rather than the group's name is what this reads.
fn qualifying_group(config: &ManagedRuleGroupConfig) -> bool {
    let targeted_bot_control = config
        .aws_managed_rules_bot_control_rule_set
        .as_ref()
        .is_some_and(|bot_control| bot_control.inspection_level == INSPECTION_LEVEL_TARGETED);
    targeted_bot_control
        || config.aws_managed_rules_atp_rule_set.is_some()
        || config.aws_managed_rules_acfp_rule_set.is_some()
}

/// Whether a managed rule group STATEMENT runs a group in a configuration that qualifies
/// the web ACL for the client SDK's challenge ([`qualifying_group`]).
///
/// The statement's own `ManagedRuleGroupConfigs` is what puts such a group in force, so a
/// statement that carries none runs no qualifying configuration however the group is named.
pub fn qualifying_managed_rule_group(
    managed: &crate::ops::types::ManagedRuleGroupStatement,
) -> bool {
    managed
        .managed_rule_group_configs
        .as_deref()
        .is_some_and(|configs| configs.iter().any(qualifying_group))
}

/// Whether `rules` carries a managed rule group that QUALIFIES the web ACL for challenge
/// SDK injection.
///
/// Walked over the whole rule tree with an explicit worklist, like every other
/// statement judgement of a save ([`nested_statements`]), so a managed rule group run
/// from inside a logical statement counts too.
pub fn qualifies_for_challenge_sdk_injection(rules: &[Rule]) -> bool {
    let mut pending: Vec<&Statement> = rules.iter().map(|rule| &rule.statement).collect();
    while let Some(statement) = pending.pop() {
        let qualifying = statement
            .managed_rule_group_statement
            .as_deref()
            .is_some_and(qualifying_managed_rule_group);
        if qualifying {
            return true;
        }
        pending.extend(nested_statements(statement));
    }
    false
}

/// The refusal a save earns from the CHALLENGE SDK INJECTION setting it carries, or
/// `None` when the web ACL being saved runs what the setting requires.
///
/// `AssociationConfig$ChallengeJavascriptSdkInjection` has WAF insert the challenge SDK
/// into the HTML responses a CloudFront distribution serves, and the SDK's challenge is
/// only meaningful where the web ACL runs an inspection that asks for one: "your web ACL
/// must also contain at least one of the following qualifying managed rule groups"
/// (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`),
/// so the setting requires at least one of them in the SAME web ACL
/// ([`qualifies_for_challenge_sdk_injection`]).
///
/// A save is a whole-document write, so this ONE precondition covers both ways a caller
/// can break it: turning the setting on while no group qualifies, and removing the last
/// qualifying group — or lowering Bot Control's inspection level — while the setting stays
/// on, which is the case the member's own doc spells out ("you must remove this setting in
/// the same update. Otherwise, WAF rejects the update"). Judged before anything is written,
/// so a refused save stores nothing and rotates no lock token.
///
/// WHERE the setting may be written at all is the other reading the member documents, and
/// it is the resource-type coverage every entry of an `AssociationConfig` is judged by
/// ([`association_config_refusal`], which narrows that coverage for this map to the one
/// global resource type): a save refused there never reaches this one.
pub fn challenge_sdk_injection_refusal(
    association_config: Option<&AssociationConfig>,
    rules: &[Rule],
) -> Option<WAFInvalidOperationException> {
    let asked_for = association_config
        .and_then(|config| config.challenge_javascript_sdk_injection.as_ref())
        .is_some_and(|injection| !injection.is_empty());
    (asked_for && !qualifies_for_challenge_sdk_injection(rules))
        .then(challenge_sdk_injection_unqualified_exception)
}

/// The `AssociatedResourceType` of an Application Load Balancer, whose forwarded body has
/// a default of its own ([`default_body_inspection_limit`]) and is the one type
/// `SizeInspectionLimit` `KB_8` may be written for.
pub const RESOURCE_TYPE_APPLICATION_LOAD_BALANCER: &str = "APPLICATION_LOAD_BALANCER";

/// Every `AssociatedResourceType` the model declares, read from the generated vocabulary
/// this crate carries (`crate::ops::types::ASSOCIATED_RESOURCE_TYPE_VALUES`) rather than
/// copied here, so the coverage rule below and the request boundary cannot differ on what
/// the enum holds.
///
/// The vocabulary a key of either `AssociationConfig` map is read against; every value
/// but [`RESOURCE_TYPE_CLOUDFRONT`] names a REGIONAL resource type.
pub const ASSOCIATED_RESOURCE_TYPES: &[&str] =
    crate::ops::types::ASSOCIATED_RESOURCE_TYPE_VALUES;

/// Whether a web ACL of `scope` can be put in front of a resource of
/// `resource_type` at all.
///
/// The global namespace covers the ONE global resource type — `Scope` `CLOUDFRONT` is
/// "for a global resource type, such as a Amazon CloudFront distribution" — and the
/// regional namespace covers every other `AssociatedResourceType`. A type the vocabulary
/// does not declare at all is covered by neither: the request boundary refuses such a key
/// before a save reaches this reading, so it is stated here only to keep the two
/// namespaces' coverage exhaustive.
pub fn scope_covers_resource_type(scope: &str, resource_type: &str) -> bool {
    if !ASSOCIATED_RESOURCE_TYPES.contains(&resource_type) {
        return false;
    }
    match scope {
        SCOPE_CLOUDFRONT => resource_type == RESOURCE_TYPE_CLOUDFRONT,
        SCOPE_REGIONAL => resource_type != RESOURCE_TYPE_CLOUDFRONT,
        _ => false,
    }
}

/// The `ErrorReason` WAF carries for an `AssociationConfig` entry keyed for a resource
/// type the saved web ACL's own namespace does not cover.
///
/// One sentence for the whole class — either map, any key — because the refusal carries
/// `Field` [`FIELD_SCOPE_VALUE`] and `Parameter` the scope the request named, so what a
/// caller corrects is already in the response.
pub const RESOURCE_TYPE_OUTSIDE_SCOPE_REASON: &str =
    "The resource type isn't valid for the scope of the web ACL.";

/// Whether the challenge-SDK injection map may be keyed by `resource_type` in `scope`.
///
/// A NARROWING of [`scope_covers_resource_type`] for that one map: "you can configure this
/// setting only for CloudFront distributions, using the `CLOUDFRONT` map key. WAF rejects
/// any other resource type, and the setting is not available for regional resources. To
/// configure it, use the CloudFront scope"
/// (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`)
/// — so the one key it takes is the global resource type, and the one namespace that covers
/// that key is the global one. The body-inspection limit keeps the wider coverage, which is
/// per resource type and applies in both namespaces.
fn scope_covers_injection_type(scope: &str, resource_type: &str) -> bool {
    scope == SCOPE_CLOUDFRONT && resource_type == RESOURCE_TYPE_CLOUDFRONT
}

/// The `AssociationConfig` member naming the distributions WAF inserts the challenge SDK
/// into, spelled as a request writes it on the wire.
pub const FIELD_CHALLENGE_JAVASCRIPT_SDK_INJECTION: &str = "ChallengeJavascriptSdkInjection";

/// Whether a web ACL in `scope` may carry the challenge-SDK injection map AT ALL.
///
/// "The setting is not available for regional resources. To configure it, use the CloudFront
/// scope"
/// (`smithy_query(query="doc",shape="AssociationConfig",member="ChallengeJavascriptSdkInjection")`)
/// — the member itself belongs to the global namespace, whatever resource type it is keyed
/// for, so a regional web ACL cannot carry it at all. That is a different fault from keying
/// an AVAILABLE setting for a resource type the scope does not cover
/// ([`scope_covers_injection_type`]): there the field exists and its key is wrong, here the
/// field is not offered in the namespace the request named.
fn scope_offers_injection(scope: &str) -> bool {
    scope == SCOPE_CLOUDFRONT
}

/// The `AssociationConfig` members a save SUPPLIED that the namespace it names does not
/// offer, named as the request wrote them.
///
/// One list rather than one judgement per member, because one request can supply more than
/// one and the whole set is judged together before anything is written
/// ([`unavailable_field_refusal`]).
fn unavailable_fields(scope: &str, association_config: &AssociationConfig) -> Vec<&'static str> {
    let mut unavailable: Vec<&'static str> = Vec::new();
    if association_config
        .challenge_javascript_sdk_injection
        .is_some()
        && !scope_offers_injection(scope)
    {
        unavailable.push(FIELD_CHALLENGE_JAVASCRIPT_SDK_INJECTION);
    }
    unavailable
}

/// The one sentence WAF answers a request that carries fields belonging to a feature the
/// caller may not use: fixed text end to end, naming neither the fields nor the feature.
///
/// It is stated about the REQUEST and not about a member, so nothing of the request or of
/// state reaches it — a caller is told that the call carries such fields, and which ones is
/// not part of the sentence.
const DISALLOWED_FEATURE_FIELDS: &str =
    "Your request contains fields that belong to a feature you are not allowed to use.";

/// `WAFInvalidOperationException` as WAF returns it for a request that supplied fields the
/// namespace it saves into does not offer: [`DISALLOWED_FEATURE_FIELDS`], whichever fields
/// those were.
///
/// It is the modelled `WAFInvalidOperationException` ("the operation isn't valid") rather
/// than a bad-parameter one, the refusal for a call the configuration cannot support: every
/// member the request carries is well formed on its own, and the scope it named is a value
/// the enum declares — what cannot be done is supplying that field under that namespace.
pub fn unavailable_fields_exception() -> WAFInvalidOperationException {
    WAFInvalidOperationException {
        message: Some(DISALLOWED_FEATURE_FIELDS.to_string()),
    }
}

/// The refusal a save earns for supplying an `AssociationConfig` member its own namespace
/// does not offer, or `None` when every member it supplied is available there.
///
/// Run by every operation that SAVES a web ACL, BEFORE the entries of the settings the scope
/// does offer are judged ([`association_config_refusal`]) and before what the saved document
/// RUNS is ([`challenge_sdk_injection_refusal`]): a field that is not available in the
/// namespace at all cannot earn a verdict on its key or on the rules beside it. Judged before
/// anything is written, so a refused save stores nothing and rotates no lock token.
pub fn unavailable_field_refusal(
    scope: &str,
    association_config: Option<&AssociationConfig>,
) -> Option<WAFInvalidOperationException> {
    let fields = unavailable_fields(scope, association_config?);
    (!fields.is_empty()).then(unavailable_fields_exception)
}

/// The refusal a save earns from the `AssociationConfig` it carries, or `None` when every
/// entry of it names a resource type `scope` covers for the map that holds it.
///
/// Run by every operation that SAVES a web ACL, before anything is written, so a refused
/// save stores nothing: both settings key BY RESOURCE TYPE, and a web ACL is only ever put
/// in front of the types its own namespace covers ([`scope_covers_resource_type`]) — so an
/// entry outside it names a limit or an injection that could never apply, and a client
/// reading the web ACL back would be told of one the edge never honours. The injection map
/// is narrower still ([`scope_covers_injection_type`]), and it is only offered in the global
/// namespace at all: a save supplying it under the regional one is answered for the field it
/// asked for before its key is judged here ([`unavailable_field_refusal`]).
///
/// The refusal is the modelled `WAFInvalidParameterException` naming `Field`
/// [`FIELD_SCOPE_VALUE`] and, as its `Parameter`, the `Scope` the request wrote: the
/// setting and the scope together are what is wrong, and the scope is the half the
/// response reports.
///
/// Both maps are judged, so one request earns one refusal whichever of them carries the
/// entry outside the scope — and, for an entry the scope DOES cover, the
/// `SizeInspectionLimit` it names is judged against the resource type it is keyed for
/// ([`unsupported_body_inspection_limit`]), which is a second rule on the same entry.
/// WHAT the web ACL must RUN to carry the injection at all is the other reading that
/// member documents ([`challenge_sdk_injection_refusal`]).
pub fn association_config_refusal(
    scope: &str,
    association_config: Option<&AssociationConfig>,
) -> Option<WAFInvalidParameterException> {
    let config = association_config?;
    let body_limits_outside = config
        .request_body
        .iter()
        .flatten()
        .any(|(resource_type, _limit)| !scope_covers_resource_type(scope, resource_type));
    let injection_outside = config
        .challenge_javascript_sdk_injection
        .iter()
        .flatten()
        .any(|(resource_type, _injection)| !scope_covers_injection_type(scope, resource_type));
    if body_limits_outside || injection_outside {
        return Some(invalid_parameter_exception(
            FIELD_SCOPE_VALUE,
            scope,
            RESOURCE_TYPE_OUTSIDE_SCOPE_REASON,
        ));
    }
    unsupported_body_inspection_limit(config).map(|resource_type| {
        invalid_parameter_exception(
            FIELD_ASSOCIATED_RESOURCE_TYPE,
            resource_type,
            PARAMETER_VALUE_NOT_SUPPORTED_REASON,
        )
    })
}

/// The `ParameterExceptionField` value naming the RESOURCE TYPE an `AssociationConfig`
/// entry is keyed by (`ASSOCIATED_RESOURCE_TYPE`, as
/// `smithy_query(query="shape",shape="ParameterExceptionField")` spells it). See
/// [`FIELD_RESOURCE_ARN`].
pub const FIELD_ASSOCIATED_RESOURCE_TYPE: &str = "ASSOCIATED_RESOURCE_TYPE";

/// The `SizeInspectionLimit` only an Application Load Balancer may be keyed for
/// (`smithy_query(query="shape",shape="SizeInspectionLimit")` declares it among the five
/// values).
pub const SIZE_INSPECTION_LIMIT_KB_8: &str = "KB_8";

/// The resource type an `AssociationConfig$RequestBody` entry names a
/// `DefaultSizeInspectionLimit` for that the limit it names may not be keyed for, if one
/// does.
///
/// "You can specify `KB_8` only for Application Load Balancer, with the
/// `APPLICATION_LOAD_BALANCER` resource type"
/// (`smithy_query(query="doc",shape="RequestBodyAssociatedResourceTypeConfig",member="DefaultSizeInspectionLimit")`):
/// 8 KB is the DEFAULT an Application Load Balancer forwards and the ceiling it can be
/// lowered to, while every other type forwards 16 KB by default
/// ([`default_body_inspection_limit`]) and cannot be asked for less. So an entry keyed
/// for another type at that limit asks the edge to inspect less of a body than the
/// resource forwards, which is a value that type does not take.
///
/// The entries are read in KEY order, so one request earns one refusal whatever order
/// the map came off the wire in.
fn unsupported_body_inspection_limit(config: &AssociationConfig) -> Option<&str> {
    let mut keyed: Vec<(&String, &RequestBodyAssociatedResourceTypeConfig)> =
        config.request_body.iter().flatten().collect();
    keyed.sort_by(|left, right| left.0.cmp(right.0));
    keyed
        .into_iter()
        .find(|(resource_type, limit)| {
            limit.default_size_inspection_limit == SIZE_INSPECTION_LIMIT_KB_8
                && resource_type.as_str() != RESOURCE_TYPE_APPLICATION_LOAD_BALANCER
        })
        .map(|(resource_type, _)| resource_type.as_str())
}

/// The `AssociatedResourceType` of the resource one decided request arrived at.
///
/// `protected_resource` is the ARN an association put the web ACL in front of, and `None`
/// for a resource that names its own web ACL — which is a CloudFront distribution, since
/// "for Amazon CloudFront, don't use this call. Instead, use your CloudFront distribution
/// configuration" (`AssociateWebACL`).
///
/// WHICH kind of resource an ARN names is decided in ONE place
/// ([`PROTECTED_RESOURCE_FORMS`], read through [`protected_resource_type`]), which matches
/// the resource SEGMENTS rather than the service namespace alone — so the Elastic Load
/// Balancing for Envoy proxy form is told from an Application Load Balancer's, as the two
/// `AssociatedResourceType` values for them require. A kind that catalogue holds no
/// `AssociatedResourceType` for (an AppSync GraphQL API, an Amplify application) names none
/// of this vocabulary: the setting cannot be keyed for it at all
/// ([`forwarded_body_inspection_limit`] answers what such a resource forwards).
pub fn associated_resource_type(protected_resource: Option<&str>) -> Option<&'static str> {
    let Some(arn) = protected_resource else {
        return Some(RESOURCE_TYPE_CLOUDFRONT);
    };
    let kind = protected_resource_type(arn)?;
    ASSOCIATED_RESOURCE_TYPES
        .contains(&kind)
        .then_some(kind)
}

/// The `ResourceType` of an AppSync GraphQL API, the one catalogued kind whose forwarded
/// body has a FIXED limit of its own: "for AppSync, the limit is fixed at 8 KB (8,192
/// bytes)" (`AssociationConfig`'s own doc), which is why no `AssociatedResourceType` names
/// it — there is nothing to customise.
const APPSYNC_RESOURCE_TYPE: &str = "APPSYNC";

/// The limit that doc fixes for it, stated on its own rather than borrowed from another
/// type's default, because it is a FIXED figure and not a default anything may raise.
const APPSYNC_FIXED_BODY_INSPECTION_LIMIT: usize = 8 * 1024;

/// How much of a request body the resource `protected_resource` names forwards to the web
/// ACL `web_acl` for inspection.
///
/// The ONE reading of that question, for every protected resource kind: a kind the setting
/// can be keyed for takes the entry keyed for it, or that type's own default
/// ([`body_inspection_limit`]); an AppSync GraphQL API forwards the fixed 8 KB its doc
/// states, whatever the web ACL configures; and a resource this catalogue cannot name takes
/// the default every type but an Application Load Balancer has.
pub fn forwarded_body_inspection_limit(
    web_acl: &WebACL,
    protected_resource: Option<&str>,
) -> usize {
    if let Some(resource_type) = associated_resource_type(protected_resource) {
        return body_inspection_limit(web_acl, resource_type);
    }
    if protected_resource.and_then(protected_resource_type) == Some(APPSYNC_RESOURCE_TYPE) {
        return APPSYNC_FIXED_BODY_INSPECTION_LIMIT;
    }
    default_body_inspection_limit(RESOURCE_TYPE_CLOUDFRONT)
}

/// How much of a request body a resource of `resource_type` forwards to WAF when the web
/// ACL raises the limit for no resource type.
///
/// `AssociationConfig`'s own doc states both figures: "the default setting is 8 KB (8,192
/// bytes) for Application Load Balancer and 16 KB (16,384 bytes) for the other resource
/// types". Documented limits, so they keep their documented values.
pub fn default_body_inspection_limit(resource_type: &str) -> usize {
    match resource_type {
        RESOURCE_TYPE_APPLICATION_LOAD_BALANCER => 8 * 1024,
        _ => 16 * 1024,
    }
}

/// The byte count a `SizeInspectionLimit` names
/// (`smithy_query(query="shape",shape="SizeInspectionLimit")` → `KB_8`, `KB_16`, `KB_32`,
/// `KB_48`, `KB_64`), or `None` for a value the enum does not declare.
pub fn size_inspection_limit(value: &str) -> Option<usize> {
    match value {
        "KB_8" => Some(8 * 1024),
        "KB_16" => Some(16 * 1024),
        "KB_32" => Some(32 * 1024),
        "KB_48" => Some(48 * 1024),
        "KB_64" => Some(64 * 1024),
        _ => None,
    }
}

/// How much of a request body `web_acl` inspects at a resource of `resource_type`.
///
/// [`default_body_inspection_limit`] unless the web ACL's `AssociationConfig` raises it
/// for that resource type — "you can increase the limit for each resource type in the web
/// ACL `AssociationConfig`" (`Body$OversizeHandling`) — in which case the
/// `SizeInspectionLimit` the entry names is the limit. An entry keyed for ANOTHER resource
/// type raises nothing here: the limit is per type, which is the whole point of the map.
pub fn body_inspection_limit(web_acl: &WebACL, resource_type: &str) -> usize {
    web_acl
        .association_config
        .as_ref()
        .and_then(|config| config.request_body.as_ref())
        .and_then(|per_type| per_type.get(resource_type))
        .and_then(|config| size_inspection_limit(&config.default_size_inspection_limit))
        .unwrap_or_else(|| default_body_inspection_limit(resource_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// One row of the SDK-injection table: the case, the scope, the type the injection is
    /// keyed for (`None` for a configuration naming none) and whether the save is refused.
    type InjectionRow = (&'static str, &'static str, Option<&'static str>, bool);

    /// One row of the body-limit table: the case, the type the entry is keyed for, the limit
    /// it names, the type the request arrived at and the bytes inspected for it.
    type LimitRow = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        usize,
    );

    /// One row of the resource-kind table: the case, the association's ARN, the
    /// `AssociatedResourceType` it names and the bytes such a resource forwards.
    type ResourceRow = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        usize,
    );

    /// One `AssociationConfig` keying the body limit for `resource_type`.
    fn keyed_body_limit(resource_type: &str, limit: &str) -> AssociationConfig {
        AssociationConfig {
            request_body: Some(HashMap::from([(
                resource_type.to_string(),
                RequestBodyAssociatedResourceTypeConfig {
                    default_size_inspection_limit: limit.to_string(),
                },
            )])),
            challenge_javascript_sdk_injection: None,
        }
    }

    /// RULE: a web ACL may only key an `AssociationConfig` entry by a resource type its own
    /// `Scope` covers — the global namespace covers the CloudFront resource type and the
    /// regional namespace covers every other one — and a save naming any other is refused
    /// with `Field` SCOPE_VALUE and `Parameter` the scope the request named.
    ///
    /// The rows span the whole vocabulary the model declares, in both namespaces, so every
    /// resource type is judged in the scope that covers it and in the one that does not.
    #[test]
    fn an_association_config_entry_is_admitted_only_in_the_scope_that_covers_its_type() {
        for scope in [SCOPE_CLOUDFRONT, SCOPE_REGIONAL] {
            for resource_type in ASSOCIATED_RESOURCE_TYPES {
                let covered = scope_covers_resource_type(scope, resource_type);
                let expected = (scope == SCOPE_CLOUDFRONT)
                    == (*resource_type == RESOURCE_TYPE_CLOUDFRONT);
                assert_eq!(
                    covered, expected,
                    "case {scope:?}/{resource_type:?}: expected coverage {expected}, got \
                     {covered}"
                );
                let refusal = association_config_refusal(
                    scope,
                    Some(&keyed_body_limit(resource_type, "KB_64")),
                );
                assert_eq!(
                    refusal.is_none(),
                    expected,
                    "case {scope:?}/{resource_type:?}: expected a refusal {}, got {refusal:?}",
                    !expected
                );
                if let Some(refusal) = refusal {
                    assert_eq!(
                        (refusal.field.as_deref(), refusal.parameter.as_deref()),
                        (Some(FIELD_SCOPE_VALUE), Some(scope)),
                        "case {scope:?}/{resource_type:?}: expected the scope reported under \
                         SCOPE_VALUE, got {refusal:?}"
                    );
                    let message = refusal.message.unwrap_or_default();
                    let tail = format!(", field: {FIELD_SCOPE_VALUE}, parameter: {scope}");
                    assert!(
                        message.starts_with("Error reason: ") && message.ends_with(&tail),
                        "case {scope:?}/{resource_type:?}: expected a message ending {tail:?}, \
                         got {message:?}"
                    );
                }
            }
        }
    }

    /// RULE: the challenge-SDK injection setting is offered only in the namespace that covers
    /// the global resource type, and within it may be keyed only for that type — "you can
    /// configure this setting only for CloudFront distributions, using the `CLOUDFRONT` map
    /// key. WAF rejects any other resource type, and the setting is not available for regional
    /// resources" — while a configuration carrying no entry at all is refused in neither
    /// namespace. A namespace that does not offer the field at all answers for the FIELD
    /// ([`unavailable_field_refusal`]); within the one that does, the key earns the same
    /// coverage refusal every `AssociationConfig` entry outside its scope earns.
    ///
    /// The rows span both namespaces against the global key and a regional one, each beside
    /// a qualifying managed rule group so the only thing a row can be refused for is where
    /// the setting was keyed.
    #[test]
    fn the_sdk_injection_setting_is_keyed_only_where_its_doc_allows() {
        let rows: &[InjectionRow] = &[
            ("the global namespace naming the global type", SCOPE_CLOUDFRONT, Some(RESOURCE_TYPE_CLOUDFRONT), false),
            ("the global namespace naming a regional type", SCOPE_CLOUDFRONT, Some("API_GATEWAY"), true),
            ("the regional namespace naming the global type", SCOPE_REGIONAL, Some(RESOURCE_TYPE_CLOUDFRONT), true),
            ("the regional namespace naming a regional type", SCOPE_REGIONAL, Some("API_GATEWAY"), true),
            ("the global namespace naming nothing", SCOPE_CLOUDFRONT, None, false),
            ("the regional namespace naming nothing", SCOPE_REGIONAL, None, false),
        ];
        for (case, scope, injected, refused) in rows {
            let config = AssociationConfig {
                request_body: None,
                challenge_javascript_sdk_injection: injected.map(|resource_type| {
                    HashMap::from([(
                        resource_type.to_string(),
                        crate::ops::types::ChallengeJavascriptSdkInjectionConfig {},
                    )])
                }),
            };
            // The namespace decides WHETHER the setting may be supplied at all, and that is
            // answered first: the regional namespace does not offer it, whichever resource
            // type the request keyed it for.
            let unavailable = unavailable_field_refusal(scope, Some(&config));
            assert_eq!(
                unavailable.is_some(),
                injected.is_some() && *scope != SCOPE_CLOUDFRONT,
                "case {case:?}: expected the field to be refused as unavailable only under \
                 the namespace that does not offer it, got {unavailable:?}"
            );
            if let Some(unavailable) = unavailable {
                let message = unavailable.message.unwrap_or_default();
                assert_eq!(
                    message, DISALLOWED_FEATURE_FIELDS,
                    "case {case:?}: expected WAF's own fixed sentence \
                     {DISALLOWED_FEATURE_FIELDS:?}, got {message:?}"
                );
            }
            // Within the namespace that does offer it, the key is judged by the same
            // coverage every `AssociationConfig` entry is judged by.
            let refusal = association_config_refusal(scope, Some(&config));
            assert_eq!(
                refusal.is_some(),
                *refused,
                "case {case:?}: expected a refusal {refused}, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    (refusal.field.as_deref(), refusal.parameter.as_deref()),
                    (Some(FIELD_SCOPE_VALUE), Some(*scope)),
                    "case {case:?}: expected the scope reported under SCOPE_VALUE, got \
                     {refusal:?}"
                );
            }
            // Beside a qualifying group, so the other reading of the setting refuses none
            // of these rows: what it judges is what the web ACL RUNS.
            let runs = challenge_sdk_injection_refusal(Some(&config), &qualifying_rules());
            assert!(
                runs.is_none(),
                "case {case:?}: a qualifying group is there, so nothing is owed for what the \
                 web ACL runs, got {runs:?}"
            );
        }
    }

    /// One rule running a QUALIFYING managed rule group, so a case about WHERE the setting
    /// may be written is not refused for what the web ACL runs.
    fn qualifying_rules() -> Vec<Rule> {
        vec![Rule {
            name: "bot-control".to_string(),
            priority: 0,
            statement: Statement {
                managed_rule_group_statement: Some(Box::new(
                    crate::ops::types::ManagedRuleGroupStatement {
                        vendor_name: "AWS".to_string(),
                        name: "AWSManagedRulesBotControlRuleSet".to_string(),
                        managed_rule_group_configs: Some(vec![ManagedRuleGroupConfig {
                            aws_managed_rules_bot_control_rule_set: Some(
                                crate::ops::types::AWSManagedRulesBotControlRuleSet {
                                    inspection_level: INSPECTION_LEVEL_TARGETED.to_string(),
                                    enable_machine_learning: true,
                                },
                            ),
                            ..ManagedRuleGroupConfig::default()
                        }]),
                        ..crate::ops::types::ManagedRuleGroupStatement::default()
                    },
                )),
                ..Statement::default()
            },
            override_action: Some(crate::ops::types::OverrideAction {
                none: Some(crate::ops::types::NoneAction {}),
                count: None,
            }),
            ..Rule::default()
        }]
    }

    /// RULE, the other precondition: with the setting written where it may be, the web ACL
    /// still has to run at least one of the three qualifying managed rule groups the
    /// member's doc lists — Bot Control at `TARGETED` only, not at `COMMON`.
    #[test]
    fn the_sdk_injection_setting_needs_a_qualifying_managed_rule_group() {
        let config = AssociationConfig {
            request_body: None,
            challenge_javascript_sdk_injection: Some(HashMap::from([(
                RESOURCE_TYPE_CLOUDFRONT.to_string(),
                crate::ops::types::ChallengeJavascriptSdkInjectionConfig {},
            )])),
        };
        // (case, the configuration the group runs with, whether it qualifies)
        let rows: &[(&str, ManagedRuleGroupConfig, bool)] = &[
            (
                "Bot Control at TARGETED",
                ManagedRuleGroupConfig {
                    aws_managed_rules_bot_control_rule_set: Some(
                        crate::ops::types::AWSManagedRulesBotControlRuleSet {
                            inspection_level: INSPECTION_LEVEL_TARGETED.to_string(),
                            enable_machine_learning: true,
                        },
                    ),
                    ..ManagedRuleGroupConfig::default()
                },
                true,
            ),
            (
                "Bot Control at COMMON",
                ManagedRuleGroupConfig {
                    aws_managed_rules_bot_control_rule_set: Some(
                        crate::ops::types::AWSManagedRulesBotControlRuleSet {
                            inspection_level: "COMMON".to_string(),
                            enable_machine_learning: true,
                        },
                    ),
                    ..ManagedRuleGroupConfig::default()
                },
                false,
            ),
            (
                "the account-takeover-prevention group",
                ManagedRuleGroupConfig {
                    aws_managed_rules_atp_rule_set: Some(
                        crate::ops::types::AWSManagedRulesATPRuleSet {
                            login_path: "/login".to_string(),
                            ..crate::ops::types::AWSManagedRulesATPRuleSet::default()
                        },
                    ),
                    ..ManagedRuleGroupConfig::default()
                },
                true,
            ),
            (
                "the account-creation-fraud-prevention group",
                ManagedRuleGroupConfig {
                    aws_managed_rules_acfp_rule_set: Some(
                        crate::ops::types::AWSManagedRulesACFPRuleSet {
                            creation_path: "/signup".to_string(),
                            registration_page_path: "/register".to_string(),
                            ..crate::ops::types::AWSManagedRulesACFPRuleSet::default()
                        },
                    ),
                    ..ManagedRuleGroupConfig::default()
                },
                true,
            ),
            (
                "a group with no qualifying configuration",
                ManagedRuleGroupConfig::default(),
                false,
            ),
        ];
        for (case, group, qualifies) in rows {
            let mut rules = qualifying_rules();
            if let Some(statement) = rules[0].statement.managed_rule_group_statement.as_deref_mut()
            {
                statement.managed_rule_group_configs = Some(vec![group.clone()]);
            }
            let refusal = challenge_sdk_injection_refusal(Some(&config), &rules);
            assert_eq!(
                refusal.is_none(),
                *qualifies,
                "case {case:?}: expected the save to be {}, got {refusal:?}",
                if *qualifies { "served" } else { "refused" }
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(CHALLENGE_SDK_INJECTION_UNQUALIFIED_MESSAGE),
                    "case {case:?}: expected the requirement stated, got {refusal:?}"
                );
            }
        }

        // A web ACL with no rule at all qualifies for nothing.
        let refusal = challenge_sdk_injection_refusal(Some(&config), &[]);
        assert!(
            refusal.is_some(),
            "case \"no rule at all\": expected the save to be refused, got {refusal:?}"
        );
    }

    /// RULE: the body-inspection limit is read UNDER THE RESOURCE TYPE the request arrived
    /// at — an entry keyed for another type raises nothing — and a type the web ACL raises
    /// no limit for forwards its documented default: 8 KB for an Application Load Balancer
    /// and 16 KB for every other resource type.
    #[test]
    fn the_body_limit_is_the_entry_for_the_type_the_request_arrived_at() {
        // The rows differ along the pair that decides the limit: the type the entry is
        // keyed for and the type the request arrived at.
        let rows: &[LimitRow] = &[
            ("the entry's own type", RESOURCE_TYPE_CLOUDFRONT, "KB_64", RESOURCE_TYPE_CLOUDFRONT, 64 * 1024),
            ("another type", "API_GATEWAY", "KB_64", RESOURCE_TYPE_CLOUDFRONT, 16 * 1024),
            ("another type at a load balancer", "API_GATEWAY", "KB_64", RESOURCE_TYPE_APPLICATION_LOAD_BALANCER, 8 * 1024),
            ("a load balancer's own entry", RESOURCE_TYPE_APPLICATION_LOAD_BALANCER, "KB_8", RESOURCE_TYPE_APPLICATION_LOAD_BALANCER, 8 * 1024),
            ("a value outside the enum", RESOURCE_TYPE_CLOUDFRONT, "KB_1024", RESOURCE_TYPE_CLOUDFRONT, 16 * 1024),
        ];
        for (case, keyed_for, limit, arrived_at, expected) in rows {
            let web_acl = WebACL {
                association_config: Some(keyed_body_limit(keyed_for, limit)),
                ..WebACL::default()
            };
            let read = body_inspection_limit(&web_acl, arrived_at);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected} bytes inspected at {arrived_at:?}, got \
                 {read}"
            );
        }
    }

    /// RULE: which resource type a decided request arrived at is read off the association
    /// that put the web ACL in front of the resource, through the one catalogue of protected
    /// resource forms this crate has — so the two Elastic Load Balancing forms are told
    /// apart — and a resource that names its own web ACL is a CloudFront distribution. A
    /// kind no `AssociatedResourceType` names forwards its own documented limit instead.
    #[test]
    fn the_resource_type_of_a_request_is_read_off_the_association() {
        let rows: &[ResourceRow] = &[
            (
                "a distribution naming its own web ACL",
                None,
                Some(RESOURCE_TYPE_CLOUDFRONT),
                16 * 1024,
            ),
            (
                "an application load balancer",
                Some("arn:aws:elasticloadbalancing:us-east-1:111122223333:loadbalancer/app/one/abc"),
                Some(RESOURCE_TYPE_APPLICATION_LOAD_BALANCER),
                8 * 1024,
            ),
            (
                "an Elastic Load Balancing for Envoy proxy, whose form is not the balancer's",
                Some("arn:aws:elasticloadbalancing:us-east-1:111122223333:proxy/one:abc"),
                Some("ELB_PROXY"),
                16 * 1024,
            ),
            (
                "an api gateway stage",
                Some("arn:aws:apigateway:us-east-1::/restapis/abcdefghij/stages/prod"),
                Some("API_GATEWAY"),
                16 * 1024,
            ),
            (
                "an agentcore gateway",
                Some("arn:aws:bedrock-agentcore:us-east-1:111122223333:gateway/one"),
                Some("AGENTCORE_GATEWAY"),
                16 * 1024,
            ),
            (
                "an AppSync GraphQL API, whose limit is fixed",
                Some("arn:aws:appsync:us-east-1:111122223333:apis/abcdefg"),
                None,
                8 * 1024,
            ),
            (
                "a value that names no protected resource at all",
                Some("not-an-arn"),
                None,
                16 * 1024,
            ),
        ];
        for (case, protected_resource, expected, forwarded) in rows {
            let read = associated_resource_type(*protected_resource);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected the type {expected:?}, got {read:?}"
            );
            // The limit such a resource forwards when the web ACL raises none for it: its
            // own type's default, the fixed limit for a kind that has one, and the general
            // default for a resource this catalogue cannot name.
            let limit =
                forwarded_body_inspection_limit(&WebACL::default(), *protected_resource);
            assert_eq!(
                limit, *forwarded,
                "case {case:?}: expected {forwarded} bytes forwarded, got {limit}"
            );
        }
    }
}
