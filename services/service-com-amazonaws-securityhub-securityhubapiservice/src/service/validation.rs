// SPDX-License-Identifier: CC0-1.0

//! How this service answers a request refused for a value outside a constraint its model
//! declares.
//!
//! # The rule
//!
//! Such a value never reaches a handler: the framework's own walk refuses the request
//! before one runs, and renders that refusal from the protocol's pre-dispatch envelope —
//! a body carrying the protocol's own discriminator and a lowercase sentence, which is not
//! what this service answers and which no service seam is handed. This layer answers it
//! instead, with the CLIENT-INPUT ERROR the addressed operation's own model declares (HTTP
//! 400), rendered in the envelope every failure of this service carries
//! ([`crate::scaffolded::Enveloped`]: the error shape's own `Message` and `Code`, the
//! exception's name in `Type`, and the response's own `RequestId`) through the codec the
//! request is served in — so the body, the media type and the `x-amzn-errortype` header are
//! the ones a handler-raised failure of this service already answers with.
//!
//! Which exception that is comes from the MODEL, not from this layer: an operation that
//! declares `ValidationException` names it, an operation that declares
//! `InvalidInputException` instead names that one ("the request was rejected because you
//! supplied an invalid or out-of-range value for an input parameter" is what its own
//! documentation says it reports), and an operation that declares neither states no
//! client-input error of its own, so its refusal is left to the framework
//! ([`refusal_of`]).
//!
//! The `Message` names the refused parameter and the requirement the model publishes for
//! it. Two classes are stated:
//!
//! * a value outside a `@range`: the parameter, the value and the bound — the maximum
//!   stated bare, the minimum quoted;
//! * a value outside the providers a CSPM connector supports: an unsupported PROVIDER TYPE,
//!   listing the providers that are supported, each spelled as this model spells a cloud
//!   provider's name (`CloudProviderName`) rather than as the enum's own wire value, so the
//!   sentence lists what the model publishes and not a set written here.
//!
//! One thing about the first sentence is a fact about the serving operation rather than
//! about the request: the CONNECTOR plane states the requirement without quoting the value
//! at all ("Value is greater than maximum value: …"), where every other operation quotes it
//! ("'101' is greater than maximum value: …") — the same value, refused in the same call,
//! is quoted by one operation and withheld by the next. So each operation carries the form
//! it states ([`Submitted`]) and the sentences themselves stay here, stated once.
//!
//! Every other constraint class keeps the framework's own wording: nothing records this
//! service's words for an absent required member, a value outside a `@length` bound, a
//! value outside a `@pattern` or one outside any other enumerated type's value set, so a
//! refusal carrying one is declined WHOLE rather than reported half in this service's voice
//! and half in the framework's.
//!
//! # Where it is reached from
//!
//! [`Refusing`] is the wrapper every operation of this service is served behind
//! ([`super`]). It reads the violations through the shared collecting walk
//! ([`::service_common::validation`]) — the framework's own deserializer and constraint
//! walk — so this layer cannot refuse a request the walk behind it would admit, nor find a
//! different violation set from it.
//!
//! It is a wrapper of this crate's own rather than
//! [`::service_common::front_door::FrontDoor`] for one reason: that door exists to tell a
//! value the BODY carried from one the URI carried, a distinction this service does not
//! make (the model binds the same `MaxResults` to the query string on one operation and to
//! the body on another, and both are refused with the one sentence above), and its answers
//! are a table's `fn` pointers, which cannot carry the two per-operation facts above.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::api_parameter_path;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, ServerHttpProtocol, Service,
};

use crate::ops::types::shared_types::{
    CLOUD_PROVIDER_NAME_VALUES, CSPM_CONNECTOR_PROVIDER_NAME_VALUES,
    SCHEMA_INVALID_INPUT_EXCEPTION, SCHEMA_VALIDATION_EXCEPTION,
};
use crate::ops::types::{InvalidInputException, ValidationException};

/// The status every client-input error of this model declares (`httpError 400`).
const CLIENT_INPUT_STATUS: u16 = 400;

/// How a sentence that states no value opens: the bare word where the quoted value would
/// have been (`Value is greater than maximum value: 100.`).
const WITHOUT_THE_VALUE: &str = "Value";

/// The client-input error one operation names such a refusal with — the shape its own model
/// declares for a value it will not accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// `com.amazonaws.securityhub#ValidationException`, declared by the v2 surface and the
    /// connector plane.
    ValidationException,
    /// `com.amazonaws.securityhub#InvalidInputException`, declared by the CSPM surface.
    InvalidInputException,
}

impl Named {
    /// The wire error code: the shape's own name, which is what the `x-amzn-errortype`
    /// header, the body's discriminator and the envelope's `Type` all report.
    fn code(self) -> &'static str {
        match self {
            Self::ValidationException => "ValidationException",
            Self::InvalidInputException => "InvalidInputException",
        }
    }
}

/// Whether the sentence an operation states QUOTES the value the request carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Submitted {
    /// The sentence quotes the value the caller sent (`'101' is greater than …`).
    Quoted,
    /// The sentence names the requirement alone (`Value is greater than …`), whatever the
    /// caller sent.
    Withheld,
}

/// What one operation's refusal of a value outside a modelled constraint looks like: the
/// two facts that are the operation's rather than the service's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    /// The client-input error the operation's own model declares, or `None` for an
    /// operation whose model declares none — whose refusal this layer leaves alone.
    named: Option<Named>,
    /// The form the operation's sentence states the refused value in.
    submitted: Submitted,
}

/// The operations whose model declares `ValidationException`; every other operation of this
/// service declares `InvalidInputException`, bar the three in
/// [`DECLARING_NO_CLIENT_INPUT_ERROR`].
///
/// Read off the model (`smithy_query(query="operation", operation="…")` reports each
/// operation's `errors`), and held to it by
/// `every_operation_names_the_client_input_error_its_model_declares`, so an operation whose
/// error list changes fails there rather than silently naming a shape it does not declare.
const DECLARING_VALIDATION_EXCEPTION: &[&str] = &[
    "BatchUpdateFindingsV2",
    "CancelExportJobV2",
    "CreateAggregatorV2",
    "CreateAutomationRuleV2",
    "CreateConnector",
    "CreateConnectorV2",
    "CreateTicketV2",
    "DeleteAggregatorV2",
    "DeleteAutomationRuleV2",
    "DeleteConnector",
    "DeleteConnectorV2",
    "DescribeProductsV2",
    "DescribeSecurityHubV2",
    "DisableSecurityHubFeatureV2",
    "DisableSecurityHubV2",
    "EnableSecurityHubFeatureV2",
    "EnableSecurityHubV2",
    "GenerateRecommendedPolicyV2",
    "GetAggregatorV2",
    "GetAutomationRuleV2",
    "GetConnector",
    "GetConnectorV2",
    "GetExportJobV2",
    "GetFindingStatisticsV2",
    "GetFindingsTrendsV2",
    "GetFindingsV2",
    "GetRecommendedPolicyV2",
    "GetRemediationsV2",
    "GetResourcesStatisticsV2",
    "GetResourcesTrendsV2",
    "GetResourcesV2",
    "GetSoftwareResourcesV2",
    "GetSoftwareStatisticsV2",
    "GetSoftwareV2",
    "ListAggregatorsV2",
    "ListAutomationRulesV2",
    "ListConnectors",
    "ListConnectorsV2",
    "ListExportJobsV2",
    "ListExposuresByRemediationV2",
    "ListFreeTrialStatusesV2",
    "RegisterConnectorV2",
    "StartExportJobV2",
    "UpdateAggregatorV2",
    "UpdateAutomationRuleV2",
    "UpdateConnector",
    "UpdateConnectorV2",
];

/// The operations whose model declares NEITHER client-input error, so this layer states
/// nothing for them: a refusal that named a shape the operation does not declare would be
/// unmodelled to a client generated from this model.
const DECLARING_NO_CLIENT_INPUT_ERROR: &[&str] = &[
    "DisableSecurityHub",
    "EnableSecurityHub",
    "ListEnabledProductsForImport",
];

/// The CONNECTOR plane: the operations of the CSPM `Connector` and the `ConnectorV2`
/// resources, whose sentence withholds the value the request carried.
///
/// Stated as the whole plane rather than as the two list operations the recordings cover,
/// because the form belongs to the layer that serves these operations and not to one
/// member: every operation of the plane states its refusals the same way.
const WITHHOLDING_THE_SUBMITTED_VALUE: &[&str] = &[
    "CreateConnector",
    "CreateConnectorV2",
    "DeleteConnector",
    "DeleteConnectorV2",
    "GetConnector",
    "GetConnectorV2",
    "ListConnectors",
    "ListConnectorsV2",
    "RegisterConnectorV2",
    "UpdateConnector",
    "UpdateConnectorV2",
];

/// How `operation` refuses a value outside a modelled constraint.
///
/// Read once, where the operation is served, so a request pays no lookup.
#[must_use]
pub fn refusal_of(operation: &str) -> Refusal {
    let named = if DECLARING_NO_CLIENT_INPUT_ERROR.contains(&operation) {
        None
    } else if DECLARING_VALIDATION_EXCEPTION.contains(&operation) {
        Some(Named::ValidationException)
    } else {
        Some(Named::InvalidInputException)
    };
    let submitted = if WITHHOLDING_THE_SUBMITTED_VALUE.contains(&operation) {
        Submitted::Withheld
    } else {
        Submitted::Quoted
    };
    Refusal { named, submitted }
}

/// One operation of this service, served behind its own refusal of a value outside a
/// modelled constraint.
///
/// A request that breaks nothing the layer states reaches the operation untouched, and the
/// modelled auth schemes stay the operation's own, so wrapping changes neither which
/// requests are served nor which schemes sign them.
pub struct Refusing<O> {
    /// The operation behind the layer.
    operation: O,
    /// How this operation refuses such a value ([`refusal_of`]).
    refusal: Refusal,
}

impl<O> Refusing<O> {
    /// Serve `operation` behind the refusal `refusal` describes.
    pub fn new(operation: O, refusal: Refusal) -> Self {
        Self {
            operation,
            refusal,
        }
    }
}

impl<O: Operation + ErasedOperation> ErasedOperation for Refusing<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The answer is computed in one call that reads, uses and drops the codec:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            match self.answer(svc, req) {
                Some(response) => response,
                None => self.operation.run(svc, req, ctx).await,
            }
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not change
    /// which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

impl<O: Operation> Refusing<O> {
    /// This layer's answer to `req`, or `None` when it breaks nothing the layer states — in
    /// which case the operation behind it is served, and a violation the layer declines is
    /// refused by the framework's own walk exactly as it was before.
    fn answer(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        // The codec the request is SERVED in, resolved the way the framework's own dispatch
        // resolves it: the author's `override_protocol` when the service replaces the
        // model-derived one, else the one the definition selects FOR THIS REQUEST. A layer
        // that read the request with a different codec from the operation behind it would
        // find a different violation set — or none at all.
        let protocol = svc
            .override_protocol()
            .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
        let refused =
            ::service_common::validation::refusing_violations_with_echoes::<O>(protocol, req);
        answered(&refused, protocol, self.refusal)
    }
}

/// This service's answer to `refused`, serialized through `protocol`: the operation's own
/// client-input error in the envelope every failure of this service carries.
///
/// The ONE place such a refusal is rendered, so neither the member a value travelled in nor
/// the operation addressed decides anything about the answer beyond [`Refusal`].
fn answered(
    refused: &[(Violation, SubmittedEcho)],
    protocol: &dyn ServerHttpProtocol,
    refusal: Refusal,
) -> Option<RtResponse> {
    let named = refusal.named?;
    let message = stated(refused, refusal.submitted)?;
    // A shape the codec could not write at all leaves the request to the layers behind this
    // one, which refuse it in the framework's own envelope: a 400 that dropped the
    // diagnosis would be worse than one worded by another layer. Nothing reaches here but
    // these two modelled shapes, whose members are two strings, so the arm is unreachable
    // for a well-formed codec rather than a failure this layer swallows.
    let rendered = match named {
        Named::ValidationException => protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &ValidationException {
                    message: Some(message),
                    // The shape declares `Code` beside `Message`, and this service fills it
                    // with the exception's own name, as every other failure of it does.
                    code: Some(named.code().to_string()),
                },
                named.code(),
            ),
            &SCHEMA_VALIDATION_EXCEPTION,
            named.code(),
            CLIENT_INPUT_STATUS,
        ),
        Named::InvalidInputException => protocol.serialize_error(
            &crate::scaffolded::Enveloped::new(
                &InvalidInputException {
                    message: Some(message),
                    code: Some(named.code().to_string()),
                },
                named.code(),
            ),
            &SCHEMA_INVALID_INPUT_EXCEPTION,
            named.code(),
            CLIENT_INPUT_STATUS,
        ),
    };
    rendered.ok()
}

/// The sentence `refused` earns, or `None` when this layer states nothing about it.
///
/// `None` when there is nothing to refuse, and when ANY violation carries a class this
/// layer has no sentence for — the whole refusal, because a caller must not read one
/// finding in this service's words and the next in the framework's. The sentence is about
/// ONE value, so the first finding is the one stated, as the walk found it.
fn stated(refused: &[(Violation, SubmittedEcho)], submitted: Submitted) -> Option<String> {
    let stated: Option<Vec<String>> = refused
        .iter()
        .map(|(violation, echo)| clause(violation, echo, submitted))
        .collect();
    stated?.into_iter().next()
}

/// What this service says about one refused value, or `None` for a class it states nothing
/// about.
///
/// One sentence per class, so the wording of a finding cannot differ with which member
/// raised it; `submitted` decides only whether the half that names the value names it.
fn clause(violation: &Violation, echo: &SubmittedEcho, submitted: Submitted) -> Option<String> {
    match &violation.kind {
        ViolationKind::MaxValue(maximum) => Some(format!(
            "Invalid parameter '{}'. {} is greater than maximum value: {maximum}.",
            parameter(&violation.path),
            stated_value(violation, echo, submitted)?
        )),
        ViolationKind::MinValue(minimum) => Some(format!(
            "Invalid parameter '{}'. {} is less than minimum value: '{minimum}'.",
            parameter(&violation.path),
            stated_value(violation, echo, submitted)?
        )),
        // A value outside the providers a CSPM connector supports: the refusal is about the
        // PROVIDER TYPE rather than about a member's value set, so it names neither the
        // member nor the value — only the providers that are supported.
        ViolationKind::EnumValue(values) if is_the_cspm_provider_set(values) => {
            Some(unsupported_cspm_provider())
        }
        // Nothing records this service's words for an absent member, a value outside a
        // `@length` bound, one outside a `@pattern` or one outside any other enumerated
        // type's value set, so such a refusal keeps the framework's wording rather than
        // being given a sentence this API has not been observed to state.
        _ => None,
    }
}

/// How a clause names the value it is about: the value the caller submitted, quoted, where
/// the operation states it, and the bare word the sentence opens with where it does not.
///
/// A value the model marks `@sensitive` is never quoted, whichever form the operation
/// states: the service does not disclose such a value, and the requirement — the parameter
/// and its bound — is what a caller needs to fix the request.
///
/// `None` for a submitted value this walk renders no text for, where the sentence would
/// quote one: a clause states the value the caller sent or no value at all, never text
/// nobody sent.
fn stated_value(violation: &Violation, echo: &SubmittedEcho, submitted: Submitted) -> Option<String> {
    if violation.sensitive {
        return Some(WITHOUT_THE_VALUE.to_string());
    }
    match submitted {
        Submitted::Quoted => match echo {
            SubmittedEcho::Rendered(value) => Some(format!("'{value}'")),
            SubmittedEcho::Absent | SubmittedEcho::Unrendered => None,
        },
        Submitted::Withheld => Some(WITHOUT_THE_VALUE.to_string()),
    }
}

/// Whether `values` is the value set `CspmConnectorProviderName` declares — the providers a
/// CSPM connector supports.
///
/// Recognised by the SET rather than by a member name, so every member of the model that
/// targets that enum is refused alike and a member added to the model needs nothing here.
fn is_the_cspm_provider_set(values: &[String]) -> bool {
    values.len() == CSPM_CONNECTOR_PROVIDER_NAME_VALUES.len()
        && values
            .iter()
            .zip(CSPM_CONNECTOR_PROVIDER_NAME_VALUES)
            .all(|(value, declared)| value == declared)
}

/// The sentence this service refuses a provider a CSPM connector does not support with.
///
/// Fixed text but for the supported providers, which come from the model
/// ([`supported_cspm_providers`]): the refused value is not named, because the requirement
/// is the set of providers and not the one value outside it.
fn unsupported_cspm_provider() -> String {
    format!(
        "Unsupported CSPM provider type. Supported types are: {}",
        supported_cspm_providers()
    )
}

/// The providers a CSPM connector supports, as that sentence lists them: each value
/// `CspmConnectorProviderName` declares, spelled as this model spells a cloud provider's
/// name, in the order the enum declares them, closed by `and`.
fn supported_cspm_providers() -> String {
    let named: Vec<&str> = CSPM_CONNECTOR_PROVIDER_NAME_VALUES
        .iter()
        .map(|provider| cloud_provider_name(provider))
        .collect();
    match named.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, leading)) => format!("{} and {last}", leading.join(", ")),
        None => String::new(),
    }
}

/// `provider` as this model spells a cloud provider's NAME: the `CloudProviderName` value
/// that names the same provider (`AZURE` -> `Azure`), which is how a sentence about a
/// provider names it, and the enum's own value where the model declares no such name.
fn cloud_provider_name(provider: &'static str) -> &'static str {
    CLOUD_PROVIDER_NAME_VALUES
        .iter()
        .copied()
        .find(|named| named.eq_ignore_ascii_case(provider))
        .unwrap_or(provider)
}

/// The parameter a violation is about, as THIS model spells it.
///
/// The framework's walk spells a member path lowerCamel, because that casing is a
/// convention of its own envelope rather than a fact of a model; every member this model
/// declares begins with a capital (`every_modelled_member_is_declared_capitalised` holds
/// the model to it), so the API spelling is recovered by restoring that capital on each
/// segment. The step the walk takes from a collection into one of its elements is not a
/// parameter of any API, so it is folded first
/// ([`api_parameter_path`](::service_common::validation_message::api_parameter_path)).
fn parameter(path: &str) -> String {
    api_parameter_path(path)
        .split('.')
        .map(capitalised)
        .collect::<Vec<String>>()
        .join(".")
}

/// `segment` with its first character upper-cased, and the rest exactly as it was.
fn capitalised(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model that generated this crate, beside it.
    const MODEL_PATH: &str = "smithy-model/com-amazonaws-securityhub-securityhubapiservice.json";

    /// One violation of `kind` at `path`, as the collecting walk hands this layer one,
    /// carrying the value the caller submitted.
    fn violation(path: &str, kind: ViolationKind, submitted: &str) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some(submitted.to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered(submitted.to_string()),
        )
    }

    /// One row of the range table: the case, the violations one request broke, the form the
    /// addressed operation states its value in, and the message the refusal states.
    type Row = (
        &'static str,
        Vec<(Violation, SubmittedEcho)>,
        Submitted,
        &'static str,
    );

    /// RULE: a value outside its member's `@range` is refused with the sentence naming the
    /// parameter and the bound the model declares — quoting the value the request carried,
    /// or naming the requirement alone where the addressed operation states it that way.
    ///
    /// The rows differ along what the rule generalises over: which half of the range was
    /// broken, which of the two sentence forms the operation states, which member and which
    /// bound, how far outside the bound the value fell, how many findings one request
    /// carries, and the depth of the member the violation names.
    #[test]
    fn a_value_outside_its_range_is_refused_naming_the_parameter_and_the_bound() {
        // (case, the violations one request broke, the form, the message)
        let rows: Vec<Row> = vec![
            (
                "a page size one past its ceiling",
                vec![violation("maxResults", ViolationKind::MaxValue("100".into()), "101")],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
            (
                "a page size far past its ceiling",
                vec![violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".into()),
                    "2147483647",
                )],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '2147483647' is greater than maximum value: 100.",
            ),
            (
                "the same ceiling on an operation that withholds the value",
                vec![violation("maxResults", ViolationKind::MaxValue("100".into()), "101")],
                Submitted::Withheld,
                "Invalid parameter 'MaxResults'. Value is greater than maximum value: 100.",
            ),
            (
                "a page size at zero, below its floor",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "0")],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '0' is less than minimum value: '1'.",
            ),
            (
                "a negative page size, below its floor",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "-1")],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '-1' is less than minimum value: '1'.",
            ),
            (
                "the same floor on an operation that withholds the value",
                vec![violation("maxResults", ViolationKind::MinValue("1".into()), "0")],
                Submitted::Withheld,
                "Invalid parameter 'MaxResults'. Value is less than minimum value: '1'.",
            ),
            (
                "another member, with another ceiling",
                vec![violation(
                    "updateStatus",
                    ViolationKind::MaxValue("10".into()),
                    "11",
                )],
                Submitted::Quoted,
                "Invalid parameter 'UpdateStatus'. '11' is greater than maximum value: 10.",
            ),
            (
                "a member nested inside a submitted structure",
                vec![violation(
                    "sortCriteria.ruleOrder",
                    ViolationKind::MinValue("1".into()),
                    "0",
                )],
                Submitted::Quoted,
                "Invalid parameter 'SortCriteria.RuleOrder'. '0' is less than minimum \
                 value: '1'.",
            ),
            (
                "an element of a submitted list",
                vec![violation(
                    "severities.1.member",
                    ViolationKind::MaxValue("99".into()),
                    "100",
                )],
                Submitted::Quoted,
                "Invalid parameter 'Severities[0]'. '100' is greater than maximum value: 99.",
            ),
            (
                "two findings at once: the first is the one stated",
                vec![
                    violation("maxResults", ViolationKind::MaxValue("100".into()), "101"),
                    violation("ruleOrder", ViolationKind::MinValue("1".into()), "0"),
                ],
                Submitted::Quoted,
                "Invalid parameter 'MaxResults'. '101' is greater than maximum value: 100.",
            ),
        ];

        for (case, refused, submitted, message) in rows {
            let actual = stated(&refused, submitted);
            assert_eq!(
                actual.as_deref(),
                Some(message),
                "case {case:?}: expected the parameter refusal {message:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a value outside the providers a CSPM connector supports is refused as an
    /// unsupported provider TYPE, listing the providers the model publishes — the same
    /// sentence whatever the caller sent, whichever member carried it and whichever form
    /// the addressed operation states a value in.
    ///
    /// The rows differ along what the rule generalises over: a value from another of this
    /// service's provider enums, one differing only in case, one no enum declares, the
    /// member that carried it, and both sentence forms.
    #[test]
    fn an_unsupported_cspm_provider_is_refused_naming_the_providers_the_model_publishes() {
        // The supported set comes from the model's own enums, so the sentence is checked
        // against what `CspmConnectorProviderName` and `CloudProviderName` declare.
        let expected = "Unsupported CSPM provider type. Supported types are: Azure and GCP";
        let cspm_providers: Vec<String> = CSPM_CONNECTOR_PROVIDER_NAME_VALUES
            .iter()
            .map(|provider| (*provider).to_string())
            .collect();

        for (case, path, submitted, sent) in [
            (
                "a provider of the connector-v2 enum",
                "providerName",
                Submitted::Quoted,
                "JIRA_CLOUD",
            ),
            (
                "a supported provider in the wrong case",
                "providerName",
                Submitted::Quoted,
                "azure",
            ),
            (
                "a provider no enum of this service declares",
                "providerName",
                Submitted::Quoted,
                "OracleCloud",
            ),
            (
                "the form that withholds a value states the same sentence",
                "providerName",
                Submitted::Withheld,
                "JIRA_CLOUD",
            ),
            (
                "a member of another name targeting the same enum",
                "provider.name",
                Submitted::Quoted,
                "AWS",
            ),
        ] {
            let refused = vec![violation(
                path,
                ViolationKind::EnumValue(cspm_providers.clone()),
                sent,
            )];
            let actual = stated(&refused, submitted);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.unwrap_or_default().contains(sent),
                "case {case:?}: the sentence names the supported providers and not the \
                 refused value"
            );
        }
    }

    /// Every other constraint class keeps the framework's wording — and so does a request
    /// that broke one this layer words AND one it does not, which is left whole.
    #[test]
    fn every_other_class_is_declined() {
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            ("no violation at all", vec![]),
            (
                "a value under a @length minimum",
                vec![violation("name", ViolationKind::MinLength(1), "")],
            ),
            (
                "a value past a @length maximum",
                vec![violation("nextToken", ViolationKind::MaxLength(512), "x")],
            ),
            (
                "a value outside a @pattern",
                vec![violation(
                    "regionLinkingMode",
                    ViolationKind::Pattern("\\S".into()),
                    " ",
                )],
            ),
            (
                "an absent required member",
                vec![violation("standardsArn", ViolationKind::MissingRequiredMember, "")],
            ),
            (
                "a value outside another enumerated type's value set",
                vec![violation(
                    "providers",
                    ViolationKind::EnumValue(vec![
                        "AWS".to_string(),
                        "Azure".to_string(),
                        "GCP".to_string(),
                    ]),
                    "OracleCloud",
                )],
            ),
            (
                "one class this layer words beside one it does not",
                vec![
                    violation("maxResults", ViolationKind::MaxValue("100".into()), "101"),
                    violation("nextToken", ViolationKind::MaxLength(512), "x"),
                ],
            ),
        ];

        for (case, refused) in rows {
            for submitted in [Submitted::Quoted, Submitted::Withheld] {
                let actual = stated(&refused, submitted);
                assert!(
                    actual.is_none(),
                    "case {case:?} ({submitted:?}): expected this layer to decline the \
                     refusal, got {actual:?}"
                );
            }
        }
    }

    /// A value this walk renders no text for is declined by the form that QUOTES the value
    /// — rather than quoting text the caller never sent — and answered by the form that
    /// names the requirement alone, which states no value to begin with.
    #[test]
    fn a_value_with_no_rendering_is_declined_only_where_the_sentence_quotes_it() {
        let refused = vec![(
            Violation {
                path: "maxResults".to_string(),
                kind: ViolationKind::MaxValue("100".into()),
                value: None,
                sensitive: false,
            },
            SubmittedEcho::Unrendered,
        )];

        // (case, the form, the message the refusal states, or `None` when it is declined)
        for (case, submitted, message) in [
            ("the form that quotes the value", Submitted::Quoted, None),
            (
                "the form that withholds it",
                Submitted::Withheld,
                Some("Invalid parameter 'MaxResults'. Value is greater than maximum value: 100."),
            ),
        ] {
            let actual = stated(&refused, submitted);
            assert_eq!(
                actual.as_deref(),
                message,
                "case {case:?}: expected {message:?}, got {actual:?}"
            );
        }
    }

    /// A value the model marks `@sensitive` is never quoted back, whichever form the
    /// addressed operation states: the sentence names the parameter and the bound, and the
    /// value the caller sent appears nowhere in it.
    #[test]
    fn a_sensitive_value_is_never_quoted_back() {
        let submitted_value = "4242424242424242";
        for (case, submitted) in [
            ("the form that quotes a value", Submitted::Quoted),
            ("the form that withholds it", Submitted::Withheld),
        ] {
            let refused = vec![(
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("100".into()),
                    value: Some(submitted_value.to_string()),
                    sensitive: true,
                },
                SubmittedEcho::Rendered(submitted_value.to_string()),
            )];
            let actual = stated(&refused, submitted);
            assert_eq!(
                actual.as_deref(),
                Some("Invalid parameter 'MaxResults'. Value is greater than maximum value: 100."),
                "case {case:?}: expected the requirement without the value, got {actual:?}"
            );
        }
    }

    /// RULE: every operation names the client-input error ITS OWN model declares —
    /// `ValidationException` where it declares one, `InvalidInputException` where it
    /// declares that instead, and nothing at all where it declares neither.
    ///
    /// Read off the MODEL rather than from a second list written here, so an operation whose
    /// error list changes fails here instead of silently answering a shape it does not
    /// declare. Every operation the model declares is checked, which is what makes the rule
    /// a statement about the whole surface rather than about the operations a recording
    /// covers.
    #[test]
    fn every_operation_names_the_client_input_error_its_model_declares() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut checked = 0usize;
        for (id, shape) in shapes {
            if shape["type"] != "operation" {
                continue;
            }
            let operation = id.rsplit('#').next().unwrap_or_default();
            let declared: Vec<&str> = shape["errors"]
                .as_array()
                .map(|errors| {
                    errors
                        .iter()
                        .filter_map(|error| error["target"].as_str())
                        .filter_map(|target| target.rsplit('#').next())
                        .collect()
                })
                .unwrap_or_default();
            let expected = if declared.contains(&"ValidationException") {
                Some(Named::ValidationException)
            } else if declared.contains(&"InvalidInputException") {
                Some(Named::InvalidInputException)
            } else {
                None
            };
            checked += 1;
            assert_eq!(
                refusal_of(operation).named,
                expected,
                "case {operation}: its model declares {declared:?}, so its refusal names \
                 {expected:?}"
            );
        }
        assert!(
            checked > 100,
            "case the model's surface: expected this service's operations, got {checked}"
        );
    }

    /// RULE behind [`parameter`]: every member this model declares begins with a capital,
    /// so restoring the capital the framework's walk lowercased recovers the API spelling
    /// exactly.
    ///
    /// Read off the MODEL rather than from a list written here, so a model that grows a
    /// member spelled another way fails here instead of silently naming a parameter no
    /// caller can find. The names a COLLECTION declares (`member`, `key`, `value`) are the
    /// walk's own steps rather than parameters of the API, and are folded away before a
    /// parameter is spelled, so only structure and union members are held to the rule.
    #[test]
    fn every_modelled_member_is_declared_capitalised() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: ::serde_json::Value =
            ::serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let mut checked = 0usize;
        for (id, shape) in shapes {
            if shape["type"] != "structure" && shape["type"] != "union" {
                continue;
            }
            let Some(members) = shape["members"].as_object() else {
                continue;
            };
            for name in members.keys() {
                checked += 1;
                assert_eq!(
                    name.as_str(),
                    capitalised(name),
                    "case {id}${name}: every member of this model is declared with a \
                     capital, so the walk's lowerCamel path can be restored to it"
                );
            }
        }
        assert!(
            checked > 100,
            "case the model's members: expected this model's structures to declare members, \
             got {checked}"
        );
    }
}
