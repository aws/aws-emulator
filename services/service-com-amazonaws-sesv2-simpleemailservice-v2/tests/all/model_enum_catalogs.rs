// SPDX-License-Identifier: CC0-1.0

//! The value set of every enumerated type this service's model declares, against the
//! value sets the service publishes and the values its members accept.
//!
//! An enumerated member arrives as a plain string, so each enum's value set is held in
//! this crate as its own catalog (`ops::types::<ENUM>_VALUES`) — the list a handler
//! enforces a member against and a refusal states. A catalog is a COPY of model data, and
//! nothing in the compiler ties a copy to the model the service is rendered from: the
//! schema walk checks that every structure declares exactly the model's members, but a
//! value added to or dropped from an enum shape leaves every catalog compiling as it was.
//! That is the tie this suite makes.
//!
//! The rule these cases pin: for every enumerated type the model declares, the value set
//! this service publishes for it is exactly the set of values that enum shape declares —
//! no value the model does not declare, and none of its values missing — and that set
//! bounds what a member carrying the enum takes on the wire: a value outside it is refused
//! `BadRequestException` and persists nothing, while a value inside it is written and
//! reported back by the read of the resource it was written on.
//!
//! The first case's table spans the class: EVERY enum shape of the model, enumerated from
//! the model itself rather than listed here, so an enum the next model refresh adds, or
//! gains or loses a value in, fails here instead of diverging silently. The wire cases then
//! drive one of those value sets end to end — `MultiServiceRouter::dispatch` with this
//! service registered, so routing, deserialization, the handler and serialization are all
//! exercised — carried beside the name of the resource it is persisted on, and nested in the
//! structure a create carries it in. Their rows span what the rule generalises over: every
//! value the model declares for the enum, each written and read back, and the refusal legs
//! — the value only the neighbouring value set holds, a declared value in another case, a
//! value of another enum of this service, and the empty value.
//!
//! What the wire cases do NOT claim is that every operation applies every value of the
//! enum its member targets: an operation may take only part of the set for a reason of its
//! own (converting a dedicated IP pool applies the managed scaling mode alone), which is
//! that operation's rule and is pinned where that operation is tested.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::ops::types::{
    ACCOUNT_SHARED_POOL_DELIVERY_MODE_VALUES, ATTACHMENT_CONTENT_DISPOSITION_VALUES,
    ATTACHMENT_CONTENT_TRANSFER_ENCODING_VALUES, BEHAVIOR_ON_MX_FAILURE_VALUES, BOUNCE_TYPE_VALUES,
    BULK_EMAIL_STATUS_VALUES, CONFIGURATION_SET_FILTER_KEY_VALUES, CONTACT_LANGUAGE_VALUES,
    CONTACT_LIST_IMPORT_ACTION_VALUES, DATA_FORMAT_VALUES,
    DELIVERABILITY_DASHBOARD_ACCOUNT_STATUS_VALUES, DELIVERABILITY_TEST_STATUS_VALUES,
    DELIVERY_EVENT_TYPE_VALUES, DIMENSION_VALUE_SOURCE_VALUES, DKIM_SIGNING_ATTRIBUTES_ORIGIN_VALUES,
    DKIM_SIGNING_KEY_LENGTH_VALUES, DKIM_STATUS_VALUES,
    EMAIL_ADDRESS_INSIGHTS_CONFIDENCE_VERDICT_VALUES, ENGAGEMENT_EVENT_TYPE_VALUES,
    EVENT_TYPE_VALUES, EXPORT_SOURCE_TYPE_VALUES, FEATURE_STATUS_VALUES, HTTPS_POLICY_VALUES,
    IDENTITY_CERTIFICATE_STATUS_VALUES, IDENTITY_FILTER_KEY_VALUES, IDENTITY_TYPE_VALUES,
    IMPORT_DESTINATION_TYPE_VALUES, JOB_STATUS_VALUES, LIST_RECOMMENDATIONS_FILTER_KEY_VALUES,
    LIST_TENANTS_FILTER_KEY_VALUES, LIST_TENANT_RESOURCES_FILTER_KEY_VALUES,
    MAIL_FROM_DOMAIN_STATUS_VALUES, MAIL_TYPE_VALUES, METRIC_AGGREGATION_VALUES,
    METRIC_DIMENSION_NAME_VALUES, METRIC_NAMESPACE_VALUES, METRIC_VALUES, PRICING_PLAN_VALUES,
    QUERY_ERROR_CODE_VALUES, RECOMMENDATION_IMPACT_VALUES, RECOMMENDATION_STATUS_VALUES,
    RECOMMENDATION_TYPE_VALUES, REPUTATION_ENTITY_FILTER_KEY_VALUES, REPUTATION_ENTITY_TYPE_VALUES,
    RESOURCE_TYPE_VALUES, REVIEW_STATUS_VALUES, SCALING_MODE_VALUES, SENDING_STATUS_VALUES,
    SHARED_POOL_DELIVERY_MODE_VALUES, SIGNATURE_FORMAT_VALUES, STATUS_VALUES,
    SUBSCRIPTION_STATUS_VALUES, SUPPRESSION_CONFIDENCE_VERDICT_THRESHOLD_VALUES,
    SUPPRESSION_LIST_IMPORT_ACTION_VALUES, SUPPRESSION_LIST_REASON_VALUES,
    SUPPRESSION_LIST_SCOPE_VALUES, TLS_POLICY_VALUES, VERIFICATION_ERROR_VALUES,
    VERIFICATION_STATUS_VALUES, WARMUP_STATUS_VALUES,
};

use crate::configuration_sets::{Reply, Ses};

/// The service's own Smithy model, the one this crate's shapes and schemas are rendered
/// from. Read at run time rather than embedded, so the file under review is the file read.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json"
);

/// The trait a Smithy enum member carries its wire value in.
const ENUM_VALUE_TRAIT: &str = "/traits/smithy.api#enumValue";

/// Every enumerated type the model declares: the shape's local name against the values it
/// declares, in the order the shape writes them down.
///
/// A member's wire value is its `@enumValue`, and the member's own name when it declares
/// none, which is the mapping Smithy gives an `enum` shape.
fn modelled_enums() -> BTreeMap<String, Vec<String>> {
    let text = std::fs::read_to_string(MODEL_PATH).expect("read this service's Smithy model");
    let model: Value = serde_json::from_str(&text).expect("parse this service's Smithy model");
    let shapes = model
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the model declares shapes");

    let mut enums = BTreeMap::new();
    for (shape_id, shape) in shapes {
        if shape.get("type").and_then(Value::as_str) != Some("enum") {
            continue;
        }
        let local = shape_id.rsplit('#').next().unwrap_or(shape_id).to_string();
        let members = shape
            .get("members")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("enum shape {local} declares members"));
        let values = members
            .iter()
            .map(|(member, declaration)| {
                declaration
                    .pointer(ENUM_VALUE_TRAIT)
                    .and_then(Value::as_str)
                    .unwrap_or(member)
                    .to_string()
            })
            .collect();
        enums.insert(local, values);
    }
    assert!(
        !enums.is_empty(),
        "case model: expected the model to declare enumerated types, got none"
    );
    enums
}

/// The values the model declares for one enum shape, by its local name.
fn modelled_values(shape: &str) -> Vec<String> {
    modelled_enums()
        .remove(shape)
        .unwrap_or_else(|| panic!("case {shape}: the model declares this enum"))
}

/// Every value set this service publishes, against the enum shape it belongs to.
///
/// One row per catalog `ops::types` declares (each `/// The values <Enum> accepts on the
/// wire.`), keyed by the shape the catalog's doc names. The rows are the service's side of
/// the rule; the model's side is read from the model.
fn published_catalogs() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        (
            "AccountSharedPoolDeliveryMode",
            ACCOUNT_SHARED_POOL_DELIVERY_MODE_VALUES,
        ),
        (
            "AttachmentContentDisposition",
            ATTACHMENT_CONTENT_DISPOSITION_VALUES,
        ),
        (
            "AttachmentContentTransferEncoding",
            ATTACHMENT_CONTENT_TRANSFER_ENCODING_VALUES,
        ),
        ("BehaviorOnMxFailure", BEHAVIOR_ON_MX_FAILURE_VALUES),
        ("BounceType", BOUNCE_TYPE_VALUES),
        ("BulkEmailStatus", BULK_EMAIL_STATUS_VALUES),
        (
            "ConfigurationSetFilterKey",
            CONFIGURATION_SET_FILTER_KEY_VALUES,
        ),
        ("ContactLanguage", CONTACT_LANGUAGE_VALUES),
        ("ContactListImportAction", CONTACT_LIST_IMPORT_ACTION_VALUES),
        ("DataFormat", DATA_FORMAT_VALUES),
        (
            "DeliverabilityDashboardAccountStatus",
            DELIVERABILITY_DASHBOARD_ACCOUNT_STATUS_VALUES,
        ),
        (
            "DeliverabilityTestStatus",
            DELIVERABILITY_TEST_STATUS_VALUES,
        ),
        ("DeliveryEventType", DELIVERY_EVENT_TYPE_VALUES),
        ("DimensionValueSource", DIMENSION_VALUE_SOURCE_VALUES),
        (
            "DkimSigningAttributesOrigin",
            DKIM_SIGNING_ATTRIBUTES_ORIGIN_VALUES,
        ),
        ("DkimSigningKeyLength", DKIM_SIGNING_KEY_LENGTH_VALUES),
        ("DkimStatus", DKIM_STATUS_VALUES),
        (
            "EmailAddressInsightsConfidenceVerdict",
            EMAIL_ADDRESS_INSIGHTS_CONFIDENCE_VERDICT_VALUES,
        ),
        ("EngagementEventType", ENGAGEMENT_EVENT_TYPE_VALUES),
        ("EventType", EVENT_TYPE_VALUES),
        ("ExportSourceType", EXPORT_SOURCE_TYPE_VALUES),
        ("FeatureStatus", FEATURE_STATUS_VALUES),
        ("HttpsPolicy", HTTPS_POLICY_VALUES),
        (
            "IdentityCertificateStatus",
            IDENTITY_CERTIFICATE_STATUS_VALUES,
        ),
        ("IdentityFilterKey", IDENTITY_FILTER_KEY_VALUES),
        ("IdentityType", IDENTITY_TYPE_VALUES),
        ("ImportDestinationType", IMPORT_DESTINATION_TYPE_VALUES),
        ("JobStatus", JOB_STATUS_VALUES),
        (
            "ListRecommendationsFilterKey",
            LIST_RECOMMENDATIONS_FILTER_KEY_VALUES,
        ),
        (
            "ListTenantResourcesFilterKey",
            LIST_TENANT_RESOURCES_FILTER_KEY_VALUES,
        ),
        ("ListTenantsFilterKey", LIST_TENANTS_FILTER_KEY_VALUES),
        ("MailFromDomainStatus", MAIL_FROM_DOMAIN_STATUS_VALUES),
        ("MailType", MAIL_TYPE_VALUES),
        ("Metric", METRIC_VALUES),
        ("MetricAggregation", METRIC_AGGREGATION_VALUES),
        ("MetricDimensionName", METRIC_DIMENSION_NAME_VALUES),
        ("MetricNamespace", METRIC_NAMESPACE_VALUES),
        ("PricingPlan", PRICING_PLAN_VALUES),
        ("QueryErrorCode", QUERY_ERROR_CODE_VALUES),
        ("RecommendationImpact", RECOMMENDATION_IMPACT_VALUES),
        ("RecommendationStatus", RECOMMENDATION_STATUS_VALUES),
        ("RecommendationType", RECOMMENDATION_TYPE_VALUES),
        (
            "ReputationEntityFilterKey",
            REPUTATION_ENTITY_FILTER_KEY_VALUES,
        ),
        ("ReputationEntityType", REPUTATION_ENTITY_TYPE_VALUES),
        ("ResourceType", RESOURCE_TYPE_VALUES),
        ("ReviewStatus", REVIEW_STATUS_VALUES),
        ("ScalingMode", SCALING_MODE_VALUES),
        ("SendingStatus", SENDING_STATUS_VALUES),
        ("SharedPoolDeliveryMode", SHARED_POOL_DELIVERY_MODE_VALUES),
        ("SignatureFormat", SIGNATURE_FORMAT_VALUES),
        ("Status", STATUS_VALUES),
        ("SubscriptionStatus", SUBSCRIPTION_STATUS_VALUES),
        (
            "SuppressionConfidenceVerdictThreshold",
            SUPPRESSION_CONFIDENCE_VERDICT_THRESHOLD_VALUES,
        ),
        (
            "SuppressionListImportAction",
            SUPPRESSION_LIST_IMPORT_ACTION_VALUES,
        ),
        ("SuppressionListReason", SUPPRESSION_LIST_REASON_VALUES),
        ("SuppressionListScope", SUPPRESSION_LIST_SCOPE_VALUES),
        ("TlsPolicy", TLS_POLICY_VALUES),
        ("VerificationError", VERIFICATION_ERROR_VALUES),
        ("VerificationStatus", VERIFICATION_STATUS_VALUES),
        ("WarmupStatus", WARMUP_STATUS_VALUES),
    ]
}

#[test]
fn every_modelled_enum_is_published_as_exactly_the_value_set_the_model_declares() {
    let modelled = modelled_enums();
    let rows = published_catalogs();
    let published: BTreeMap<&str, &[&str]> = rows.iter().copied().collect();
    assert_eq!(
        published.len(),
        rows.len(),
        "case rows: expected one row per enum shape, got {} rows for {} shapes",
        rows.len(),
        published.len()
    );

    // Every enum the model declares is published, with exactly its value set.
    for (shape, declared) in &modelled {
        let Some(catalog) = published.get(shape.as_str()) else {
            panic!(
                "case {shape}: the model declares an enumerated type with the values \
                 {declared:?}, but this service publishes no value set for it"
            );
        };
        let declared: BTreeSet<&str> = declared.iter().map(String::as_str).collect();
        let catalogued: BTreeSet<&str> = catalog.iter().copied().collect();
        assert_eq!(
            catalogued, declared,
            "case {shape}: expected the published value set to be the model's {declared:?}, \
             got {catalogued:?}"
        );
        assert_eq!(
            catalog.len(),
            catalogued.len(),
            "case {shape}: expected each value once, got {catalog:?}"
        );
    }

    // And nothing is published for a shape the model does not declare as an enum.
    for (shape, catalog) in &rows {
        assert!(
            modelled.contains_key(*shape),
            "case {shape}: expected the model to declare this enumerated type, which the \
             service publishes as {catalog:?}; the model declares {:?}",
            modelled.keys().collect::<Vec<_>>()
        );
    }
}

/// The configuration set the delivery-options cases write their value on.
const SET_NAME: &str = "model-enum-set";

/// A configuration set under [`SET_NAME`], which the delivery-options write addresses.
async fn create_set(ses: &Ses, case: &str) {
    let created = ses.create_set(json!({"ConfigurationSetName": SET_NAME})).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected 200 creating the configuration set, got {} {:?}",
        created.status,
        created.message()
    );
}

/// Write one configuration set's TLS policy, the member bound beside the set's name.
async fn put_set_tls_policy(ses: &Ses, policy: &str) -> Reply {
    ses.call(
        "PUT",
        &format!("/v2/email/configuration-sets/{SET_NAME}/delivery-options"),
        Some(json!({"TlsPolicy": policy})),
    )
    .await
}

/// The TLS policy the set's own read reports, or `""` when it reports none.
async fn reported_set_tls_policy(ses: &Ses) -> String {
    ses.get_set(SET_NAME)
        .await
        .pointer("/DeliveryOptions/TlsPolicy")
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Values outside `set`, each derived from what the model declares rather than written
/// down here: a neighbouring value set's extra values, every declared value in another
/// case, a value of an unrelated enum of this service, and the empty value.
///
/// Every derived row is filtered against `set` itself, the other case included, so a
/// refresh that declared a lower-case value for this enum would not leave a declared value
/// among the rows this answers.
fn values_outside(set: &[String], neighbour: &[String], unrelated: &[String]) -> Vec<String> {
    let held: BTreeSet<&str> = set.iter().map(String::as_str).collect();
    let lowered: Vec<String> = set.iter().map(|value| value.to_lowercase()).collect();
    let mut outside: Vec<String> = neighbour
        .iter()
        .chain(unrelated.iter())
        .chain(lowered.iter())
        .filter(|value| !held.contains(value.as_str()))
        .cloned()
        .collect();
    outside.push(String::new());
    outside
}

#[tokio::test]
async fn a_configuration_set_takes_every_tls_policy_the_model_declares() {
    // One row per value the model declares for the member's own enum, so the covered set is
    // the model's and not a list that drifted from it: every value is written onto the set
    // and reported by the set's own read, whether the write carried the member beside the
    // set's name or nested in the structure a create carries it in.
    let declared = modelled_values("TlsPolicy");
    for policy in &declared {
        let ses = Ses::new();
        create_set(&ses, policy).await;

        let written = put_set_tls_policy(&ses, policy).await;
        assert_eq!(
            (written.status, written.error_code().as_str()),
            (200, ""),
            "case {policy:?}: expected 200 from PutConfigurationSetDeliveryOptions for a value \
             the model declares, got {} {:?}",
            written.status,
            written.message()
        );
        let reported = reported_set_tls_policy(&ses).await;
        assert_eq!(
            &reported, policy,
            "case {policy:?}: expected the set to report the TLS policy it was given, got \
             {reported:?}"
        );

        // The same value nested in `CreateConfigurationSet`'s `DeliveryOptions`, on a set of
        // its own: the value set a member accepts does not depend on where the member sat.
        let nested = ses
            .create_set(json!({
                "ConfigurationSetName": format!("{SET_NAME}-nested"),
                "DeliveryOptions": {"TlsPolicy": policy},
            }))
            .await;
        assert_eq!(
            (nested.status, nested.error_code().as_str()),
            (200, ""),
            "case {policy:?}: expected 200 creating a set carrying the policy nested, got {} \
             {:?}",
            nested.status,
            nested.message()
        );
        let nested_read = ses
            .get_set(&format!("{SET_NAME}-nested"))
            .await
            .pointer("/DeliveryOptions/TlsPolicy")
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_default();
        assert_eq!(
            &nested_read, policy,
            "case {policy:?}: expected the created set to report the nested TLS policy, got \
             {nested_read:?}"
        );
    }
}

#[tokio::test]
async fn a_tls_policy_outside_the_modelled_set_is_refused() {
    // And a TLS policy the model does not declare for the member's enum is refused —
    // including the value only the neighbouring tracking policy's value set holds — leaving
    // the set on the policy it held.
    let declared = modelled_values("TlsPolicy");
    let held = declared
        .first()
        .expect("the model declares a value for this enum")
        .clone();
    let outside = values_outside(
        &declared,
        &modelled_values("HttpsPolicy"),
        &modelled_values("FeatureStatus"),
    );
    assert!(
        !outside.is_empty(),
        "case outside: expected values outside the modelled set, got none"
    );

    for policy in &outside {
        let ses = Ses::new();
        create_set(&ses, policy).await;
        let accepted = put_set_tls_policy(&ses, &held).await;
        assert_eq!(
            accepted.status,
            200,
            "case {policy:?}: expected 200 writing the policy the set then holds, got {} {:?}",
            accepted.status,
            accepted.message()
        );

        let refused = put_set_tls_policy(&ses, policy).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "BadRequestException"),
            "case {policy:?}: expected 400 BadRequestException for a value the model does not \
             declare, got {} {:?}",
            refused.status,
            refused.message()
        );
        let reported = reported_set_tls_policy(&ses).await;
        assert_eq!(
            reported, held,
            "case {policy:?}: expected the refused write to leave the set on {held:?}, got \
             {reported:?}"
        );
    }
}
