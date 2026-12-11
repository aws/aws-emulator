// SPDX-License-Identifier: CC0-1.0

//! The guardrail providers a policy engine reports: the BUILT-IN Amazon Bedrock
//! Guardrails provider every engine carries, the checks it offers, and the refusal
//! a request that tries to register it earns.
//!
//! WHY THE BUILT-IN PROVIDER LIVES HERE RATHER THAN IN THE ENGINE'S REGISTRY. The
//! map a read of an engine reports is "the guardrail providers registered on this
//! policy engine, keyed by provider ID, including the built-in `BedrockGuardrails`
//! provider" (`smithy_query(query="doc",shape="PolicyEngine",
//! member="policyInformationProviderConfiguration")`), while the map a request
//! carries is "the third-party guardrail providers to register on the policy
//! engine… Amazon Bedrock Guardrails (`BedrockGuardrails`) is a built-in provider on
//! every policy engine. You can't include it in this map"
//! (`smithy_query(query="doc",shape="CreatePolicyEngineRequest",
//! member="policyInformationProviderConfiguration")`, and the same sentence on
//! `UpdatePolicyEngineRequest`). So the built-in entry is not state a request
//! created: it belongs to every engine of this account, and each read projects it
//! beside the third-party providers that engine's own requests registered.
//!
//! WHAT IS AN ENVIRONMENT VALUE HERE. The provider's URL is the regional Amazon
//! Bedrock runtime endpoint the policy engine calls it at, and its `windowSize`
//! setting is a published number of the provider's own; neither is a modelled
//! requirement, so both are this module's values and are documented as such below.
//! The provider ID, the check names and the method names are not: they are what a
//! policy's `when guardrails` block NAMES, so a client that reads this map to decide
//! which checks it may reference depends on them.

use std::collections::HashMap;

use crate::ops::types::{
    PolicyInformationProviderCapability, PolicyInformationProviderConfiguration,
    PolicyInformationProviderCredentialProvider, PolicyInformationProviderIamCredentials,
    PolicyInformationProviderMethod, PolicyInformationProviderParameterType, ValidationException,
};

/// The provider ID the built-in guardrail provider is keyed by, in the map every
/// read of a policy engine reports and in the `BedrockGuardrails::…` names of the
/// checks it offers.
pub const BUILT_IN_POLICY_INFORMATION_PROVIDER: &str = "BedrockGuardrails";

/// The checks the built-in provider offers, keyed into `providerCapabilities` by
/// name, each with the categories its result reports.
///
/// "The checks that the provider offers, keyed by check name, such as
/// `CheckPoint::PromptAttack`. Policies call these checks in a guardrails condition
/// block" (`smithy_query(query="doc",shape="PolicyInformationProviderConfiguration",
/// member="providerCapabilities")`), so each name here is a name a policy statement
/// may write, not a label of this emulator's choosing: the three checks are Amazon
/// Bedrock Guardrails' own content-filter, prompt-attack and sensitive-information
/// assessments, and the categories are the filter types each of those assessments
/// reports.
pub const BUILT_IN_PROVIDER_CHECKS: [(&str, &[&str]); 3] = [
    (
        "BedrockGuardrails::ContentFilter",
        &CONTENT_FILTER_CATEGORIES,
    ),
    ("BedrockGuardrails::PromptAttack", &PROMPT_ATTACK_CATEGORIES),
    (
        "BedrockGuardrails::SensitiveInformation",
        &SENSITIVE_INFORMATION_CATEGORIES,
    ),
];

/// The harmful-content categories the content filter assesses, sorted by name so every
/// read reports the catalogue in the same order: Amazon Bedrock Guardrails' own
/// content-filter types, less the prompt-attack one, which the prompt-attack check
/// reports instead.
const CONTENT_FILTER_CATEGORIES: [&str; 5] =
    ["HATE", "INSULTS", "MISCONDUCT", "SEXUAL", "VIOLENCE"];

/// The categories the prompt-attack check assesses.
const PROMPT_ATTACK_CATEGORIES: [&str; 3] = ["JAILBREAK", "PROMPT_INJECTION", "PROMPT_LEAKAGE"];

/// The entity types the sensitive-information check assesses: Amazon Bedrock Guardrails'
/// own sensitive-information entity types.
const SENSITIVE_INFORMATION_CATEGORIES: [&str; 31] = [
    "ADDRESS",
    "AGE",
    "AWS_ACCESS_KEY",
    "AWS_SECRET_KEY",
    "CA_HEALTH_NUMBER",
    "CA_SOCIAL_INSURANCE_NUMBER",
    "CREDIT_DEBIT_CARD_CVV",
    "CREDIT_DEBIT_CARD_EXPIRY",
    "CREDIT_DEBIT_CARD_NUMBER",
    "DRIVER_ID",
    "EMAIL",
    "INTERNATIONAL_BANK_ACCOUNT_NUMBER",
    "IP_ADDRESS",
    "LICENSE_PLATE",
    "MAC_ADDRESS",
    "NAME",
    "PASSWORD",
    "PHONE",
    "PIN",
    "SWIFT_CODE",
    "UK_NATIONAL_HEALTH_SERVICE_NUMBER",
    "UK_NATIONAL_INSURANCE_NUMBER",
    "UK_UNIQUE_TAXPAYER_REFERENCE_NUMBER",
    "URL",
    "USERNAME",
    "US_BANK_ACCOUNT_NUMBER",
    "US_BANK_ROUTING_NUMBER",
    "US_INDIVIDUAL_TAX_IDENTIFICATION_NUMBER",
    "US_PASSPORT_NUMBER",
    "US_SOCIAL_SECURITY_NUMBER",
    "VEHICLE_IDENTIFICATION_NUMBER",
];

/// The methods every check of the built-in provider offers on its result.
///
/// "Methods include `allowed`, which reports whether a profile check allows the
/// content, and the aggregations `maxConfidenceScore`, `minConfidenceScore`,
/// `count`, and `categories`"
/// (`smithy_query(query="doc",shape="PolicyInformationProviderMethod")`): the five
/// names below are that sentence's, and the type each one returns is the one its
/// description names — a verdict, a count, a score, or the categories themselves.
const METHOD_ALLOWED: &str = "allowed";
const METHOD_COUNT: &str = "count";
const METHOD_MAX_CONFIDENCE_SCORE: &str = "maxConfidenceScore";
const METHOD_MIN_CONFIDENCE_SCORE: &str = "minConfidenceScore";
const METHOD_CATEGORIES: &str = "categories";

/// The setting name the built-in provider publishes: "The provider settings, keyed
/// by setting name, including `windowSize`. You can't change these settings"
/// (`smithy_query(query="doc",shape="PolicyInformationProviderConfiguration",
/// member="settings")`).
const SETTING_WINDOW_SIZE: &str = "windowSize";

/// How much content the built-in provider assesses in one window. An ENVIRONMENT
/// value, not a modelled one: the model names the setting but no value for it, and
/// the setting is read-only, so this is the number this emulator publishes rather
/// than a fidelity claim about any one deployment.
const WINDOW_SIZE: u64 = 1_024;

/// The names `PolicyInformationProviderParameterTypeName` accepts for the kinds used
/// below (`smithy_query(query="shape",
/// shape="PolicyInformationProviderParameterTypeName")` lists `string`, `integer`,
/// `long`, `bool`, `decimal`, `set` and `record`).
const TYPE_STRING: &str = "string";
const TYPE_BOOL: &str = "bool";
const TYPE_DECIMAL: &str = "decimal";
const TYPE_INTEGER: &str = "integer";
const TYPE_SET: &str = "set";
const TYPE_RECORD: &str = "record";

/// The field one assessed category carries: how confident the provider is that the
/// content falls in that category.
const FIELD_CONFIDENCE_SCORE: &str = "confidenceScore";

/// The URL the policy engine calls the built-in provider at: the regional Amazon
/// Bedrock runtime endpoint, since "for the built-in `BedrockGuardrails` provider,
/// IAM. The policy engine calls Amazon Bedrock Guardrails with Amazon Web Services
/// credentials instead of a credential provider"
/// (`smithy_query(query="doc",shape="PolicyInformationProviderConfiguration",
/// member="credentialProvider")`).
///
/// An ENVIRONMENT value in the same sense as the documented default URLs of the
/// third-party providers: it is the address the real service calls the provider at,
/// reported so a caller sees which endpoint the engine would reach, and not an
/// address of this emulator.
pub fn built_in_policy_information_provider_url(region: &str) -> String {
    format!("https://bedrock-runtime.{region}.amazonaws.com")
}

/// The modelled refusal of a request that names the built-in provider in its
/// provider map: "Amazon Bedrock Guardrails (`BedrockGuardrails`) is a built-in
/// provider on every policy engine. You can't include it in this map", so the entry
/// is refused rather than registered over the built-in one every read reports.
///
/// The text is fixed; the member named is the entry the request got wrong.
pub fn policy_information_provider_is_built_in(provider: &str) -> ValidationException {
    super::field_validation_failed(
        &format!("policyInformationProviderConfiguration.{provider}"),
        &format!(
            "{provider} is a built-in provider on every policy engine and cannot be \
             included in this map"
        ),
    )
}

/// A parameter type with no inner structure: one of the scalar kinds.
fn scalar_type(kind: &str) -> PolicyInformationProviderParameterType {
    PolicyInformationProviderParameterType {
        parameter_type: kind.to_string(),
        items: None,
        fields: None,
        required: None,
    }
}

/// A `set` whose elements are `items`: "The type of the elements, when
/// `parameterType` is `set`".
fn set_of(items: PolicyInformationProviderParameterType) -> PolicyInformationProviderParameterType {
    PolicyInformationProviderParameterType {
        parameter_type: TYPE_SET.to_string(),
        items: Some(Box::new(items)),
        fields: None,
        required: None,
    }
}

/// A `record` carrying `fields`, of which `required` names the ones that are always
/// present: "The fields and their types, keyed by field name, when `parameterType` is
/// `record`" and "The names of the fields that are always present, when `parameterType`
/// is `record`".
fn record_of(
    fields: &[(&str, PolicyInformationProviderParameterType)],
    required: &[&str],
) -> PolicyInformationProviderParameterType {
    PolicyInformationProviderParameterType {
        parameter_type: TYPE_RECORD.to_string(),
        items: None,
        fields: Some(
            fields
                .iter()
                .map(|(name, kind)| ((*name).to_string(), kind.clone()))
                .collect(),
        ),
        required: Some(required.iter().map(|name| (*name).to_string()).collect()),
    }
}

/// What a check of the built-in provider returns: a RECORD carrying one field per
/// category that check assesses, each the provider's confidence that the assessed
/// content falls in that category, which is what the documented aggregations read.
///
/// A check assesses every category it offers on every call, so each field is always
/// present and all of them are `required`; the score inside one is always there too.
fn check_result(categories: &[&str]) -> PolicyInformationProviderParameterType {
    let assessed = record_of(
        &[(FIELD_CONFIDENCE_SCORE, scalar_type(TYPE_DECIMAL))],
        &[FIELD_CONFIDENCE_SCORE],
    );
    let fields: Vec<(&str, PolicyInformationProviderParameterType)> = categories
        .iter()
        .map(|category| (*category, assessed.clone()))
        .collect();
    record_of(&fields, categories)
}

/// One method on a check's result: called on `input_type`, taking no arguments —
/// "The list is empty when the method takes no arguments" — and returning
/// `output_type`.
fn method(
    input_type: PolicyInformationProviderParameterType,
    output_type: PolicyInformationProviderParameterType,
) -> PolicyInformationProviderMethod {
    PolicyInformationProviderMethod {
        input_type,
        argument_types: Vec::new(),
        output_type,
    }
}

/// One check of the built-in provider: it takes the content to assess and the categories
/// to assess it for, each a set of strings — "For example, `CheckPoint::Custom` takes a
/// profile name as a string, followed by the content to assess as a set" — returns the
/// result record above, and offers the documented verdict and aggregations on it.
///
/// Each method is called ON the result and takes no argument of its own, so its
/// `inputType` is the check's own `outputType` and its `argumentTypes` is empty.
fn built_in_capability(categories: &[&str]) -> PolicyInformationProviderCapability {
    let result = check_result(categories);
    let methods = [
        (METHOD_ALLOWED, scalar_type(TYPE_BOOL)),
        (METHOD_COUNT, scalar_type(TYPE_INTEGER)),
        (METHOD_MAX_CONFIDENCE_SCORE, scalar_type(TYPE_DECIMAL)),
        (METHOD_MIN_CONFIDENCE_SCORE, scalar_type(TYPE_DECIMAL)),
        (METHOD_CATEGORIES, set_of(scalar_type(TYPE_STRING))),
    ];
    PolicyInformationProviderCapability {
        argument_types: vec![
            set_of(scalar_type(TYPE_STRING)),
            set_of(scalar_type(TYPE_STRING)),
        ],
        output_type: result.clone(),
        available_methods: Some(
            methods
                .into_iter()
                .map(|(name, output)| (name.to_string(), method(result.clone(), output)))
                .collect(),
        ),
    }
}

/// The built-in provider as every read of a policy engine in `region` reports it:
/// the IAM credential type only it uses, the endpoint the engine calls it at, its
/// read-only settings and the checks it offers.
pub fn built_in_policy_information_provider(region: &str) -> PolicyInformationProviderConfiguration {
    PolicyInformationProviderConfiguration {
        // "Only the built-in `BedrockGuardrails` provider reports this value, and
        // you can't specify it in a request."
        credential_provider: PolicyInformationProviderCredentialProvider::Iam(
            PolicyInformationProviderIamCredentials {},
        ),
        url: built_in_policy_information_provider_url(region),
        settings: HashMap::from([(
            SETTING_WINDOW_SIZE.to_string(),
            ::aws_smithy_types::Document::Number(::aws_smithy_types::Number::PosInt(WINDOW_SIZE)),
        )]),
        provider_capabilities: BUILT_IN_PROVIDER_CHECKS
            .iter()
            .map(|(check, categories)| ((*check).to_string(), built_in_capability(categories)))
            .collect(),
    }
}
