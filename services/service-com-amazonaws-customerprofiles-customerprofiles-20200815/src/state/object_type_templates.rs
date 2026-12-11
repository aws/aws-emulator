// SPDX-License-Identifier: CC0-1.0

//! The profile object type TEMPLATES the service publishes: the catalog
//! `ListProfileObjectTypeTemplates` reports, the definition
//! `GetProfileObjectTypeTemplate` serves for one of them, the settings a
//! `PutProfileObjectType` that names one inherits, and the sentence the operations
//! addressing an unpublished one word their refusal with.
//!
//! A template is "a predefined ProfileObjectType, such as 'Salesforce-Account' or
//! 'Salesforce-Contact'. When a user sends a ProfileObject, using the PutProfileObject
//! API, with an ObjectTypeName that matches one of the TemplateIds, it uses the mappings
//! from the template" (`GetProfileObjectTypeTemplate`). So a template is NOT a resource a
//! caller creates: it is reference data the service publishes the same way for every
//! account and Region, which is why the catalog below is a constant of this crate and no
//! domain holds one. It is also why the mapping an ingest reads a template-backed object
//! type through comes from the template rather than from the stored definition
//! ([`super::StoredObjectType::mapping`]): that definition stores no fields, because
//! `PutProfileObjectType` refuses a request that carries the template AND the members the
//! template supplies.
//!
//! WHAT THE CATALOG IS BUILT FROM. The templates are one per (source application, source
//! object) pair this service's own API names:
//!
//! * the applications are the ones the model's connector type declares — "Customer
//!   Profiles supports Salesforce, Zendesk, Marketo, ServiceNow and Amazon S3"
//!   (`smithy_query(query="shape", shape="SourceConnectorProperties")`) — plus the two
//!   whose event types `PutIntegration$ObjectTypeNames` names ("an event type from an
//!   external application such as Segment or Shopify ... SegmentIdentify,
//!   ShopifyCreateCustomers, ShopifyUpdateCustomers, ShopifyCreateDraftOrders,
//!   ShopifyUpdateDraftOrders, ShopifyCreateOrders, and ShopifyUpdatedOrders"), and the
//!   contact records of the contact centre the service is part of;
//! * the objects are the ones the service's PREDEFINED SEARCH KEYS name, each key being
//!   the identifier of one source object: `_ctrContactId`, `_marketoLeadId`,
//!   `_salesforceAccountId`, `_salesforceContactId`, `_salesforceAssetId`,
//!   `_zendeskUserId`, `_zendeskExternalId`, `_zendeskTicketId`, `_serviceNowSystemId`,
//!   `_serviceNowIncidentId`, `_segmentUserId`, `_shopifyCustomerId`, `_shopifyOrderId`
//!   (`SearchProfiles$KeyName`, [`super::PREDEFINED_SEARCH_KEYS`]). Each template's UNIQUE
//!   key is therefore the predefined key of the object it reads, so a profile an ingested
//!   object attaches to is afterwards searchable by exactly the key the API publishes for
//!   that source.
//!
//! The FIELD and KEY maps each template carries, and the timestamp format each source
//! writes, are this emulator's own rendering of those pairs: AWS's published template
//! bodies are not in the model and are not recorded here, so each field maps a member of
//! the source object onto the member of the standard profile model that member belongs to
//! — `Source` as "_source.FirstName, where '_source' is a ProfileObjectType of a Zendesk
//! user and 'FirstName' is a field in that ObjectType" and `Target` as
//! "_profile.Address.PostalCode" (`smithy_query(query="shape", shape="ObjectTypeField")`).
//! A recorded `GetProfileObjectTypeTemplate` response is what would replace one of these
//! bodies with the service's own.

use std::collections::HashMap;

use crate::ops::types::{ListProfileObjectTypeTemplateItem, ObjectTypeField, ObjectTypeKey};

/// The prefix a field's `Source` path carries: "_source.FirstName, where '_source' is a
/// ProfileObjectType ... and 'FirstName' is a field in that ObjectType", so a field reads
/// its own name out of the object it came from.
const SOURCE_PREFIX: &str = "_source.";

/// `FieldContentType` for a field holding a person's name — one of the values the model's
/// enum declares (`smithy_query(query="shape", shape="FieldContentType")`), beside
/// [`CONTENT_TYPE_EMAIL_ADDRESS`], [`CONTENT_TYPE_PHONE_NUMBER`] and the
/// [`STRING`](super::CONTENT_TYPE_STRING) and [`NUMBER`](super::CONTENT_TYPE_NUMBER) the
/// rest of this service already names.
const CONTENT_TYPE_NAME: &str = "NAME";

/// `FieldContentType` for a field holding an email address.
const CONTENT_TYPE_EMAIL_ADDRESS: &str = "EMAIL_ADDRESS";

/// `FieldContentType` for a field holding a telephone number.
const CONTENT_TYPE_PHONE_NUMBER: &str = "PHONE_NUMBER";

/// One published template: what the catalog lists it as, the settings a definition built
/// from it inherits, and the mapping an object ingested under it is read through.
#[derive(Debug, Clone)]
pub struct ObjectTypeTemplate {
    /// `TemplateId` — "a unique identifier for the object template".
    pub template_id: String,
    /// `SourceName` — "the name of the source of the object template".
    pub source_name: String,
    /// `SourceObject` — "the source of the object template".
    pub source_object: String,
    /// `AllowProfileCreation`: whether an object this template reads may create the
    /// profile it belongs to when none matches.
    pub allow_profile_creation: bool,
    /// `StoreOnly`: whether objects of this type are stored without being mapped onto a
    /// profile. Every published template maps its source's data onto the standard profile
    /// model, so none of them is store-only.
    pub store_only: bool,
    /// `SourceLastUpdatedTimestampFormat` — "the format of your
    /// sourceLastUpdatedTimestamp", as the source application writes it.
    pub source_last_updated_timestamp_format: Option<String>,
    /// `Fields` — "a map of the name and ObjectType field".
    pub fields: HashMap<String, ObjectTypeField>,
    /// `Keys` — "a list of unique keys that can be used to map data to the profile".
    pub keys: HashMap<String, Vec<ObjectTypeKey>>,
}

impl ObjectTypeTemplate {
    /// This template as the CATALOG reports it: `ListProfileObjectTypeTemplateItem` is
    /// "a ProfileObjectTypeTemplate in a list of ProfileObjectTypeTemplates", carrying the
    /// three members that identify one — the rest of a template is served by
    /// `GetProfileObjectTypeTemplate`.
    pub fn listed(&self) -> ListProfileObjectTypeTemplateItem {
        ListProfileObjectTypeTemplateItem {
            template_id: Some(self.template_id.clone()),
            source_name: Some(self.source_name.clone()),
            source_object: Some(self.source_object.clone()),
        }
    }
}

/// The field and key maps one object type is READ through when an object is ingested under
/// it: the definition's own, or the template's for a definition built from one.
#[derive(Debug, Clone, Default)]
pub struct ObjectTypeMapping {
    /// `Fields`: which member of the ingested object maps onto which member of the
    /// standard profile model.
    pub fields: Option<HashMap<String, ObjectTypeField>>,
    /// `Keys`: which fields identify the object and tie it to a profile.
    pub keys: Option<HashMap<String, Vec<ObjectTypeKey>>>,
}

impl super::StoredObjectType {
    /// The mapping an object ingested under this type is read through.
    ///
    /// A definition that names a template STORES no fields or keys — the two are refused
    /// beside a `TemplateId` — and the template is what supplies them: "when a user sends
    /// a ProfileObject ... with an ObjectTypeName that matches one of the TemplateIds, it
    /// uses the mappings from the template". Every other definition is read through the
    /// fields and keys it was given.
    pub fn mapping(&self) -> ObjectTypeMapping {
        match self.template_id.as_deref().and_then(object_type_template) {
            Some(template) => ObjectTypeMapping {
                fields: Some(template.fields),
                keys: Some(template.keys),
            },
            None => ObjectTypeMapping {
                fields: self.fields.clone(),
                keys: self.keys.clone(),
            },
        }
    }
}

/// Every published template, in `TemplateId` order — the order
/// `ListProfileObjectTypeTemplates` walks them in, so one page's cursor resumes the next.
pub fn object_type_templates() -> Vec<ObjectTypeTemplate> {
    TEMPLATE_CATALOG.iter().map(built_template).collect()
}

/// The template `template_id` names, or `None` for an identifier the service publishes no
/// template for.
pub fn object_type_template(template_id: &str) -> Option<ObjectTypeTemplate> {
    TEMPLATE_CATALOG
        .iter()
        .find(|spec| spec.template_id == template_id)
        .map(built_template)
}

/// The `ResourceNotFoundException` message the template READ words an identifier the
/// service publishes no template for with: the resource kind as the model spells the shape
/// (`ProfileObjectTypeTemplate`), the `TemplateId` the request's URI label carried, and
/// "not found".
pub fn object_type_template_not_found(template_id: &str) -> String {
    format!("ProfileObjectTypeTemplate {template_id} not found.")
}

/// The `BadRequestException` message a request that BUILDS a definition from a template
/// the service publishes none of is refused with: that path reports the absence as an
/// invalid input, in the sentence the API words a template's absence with — the resource as
/// the request member spells it (`Template`), the identifier the request carried, and "not
/// found." — rather than naming the shape the template READ reports it as
/// ([`object_type_template_not_found`]).
pub fn invalid_object_type_template(template_id: &str) -> String {
    format!("Template {template_id} not found.")
}

/// One catalog entry, as the table below states it: the template's identity, the settings a
/// definition built from it inherits, and the field and key maps an object it reads is read
/// through.
struct TemplateSpec {
    /// `TemplateId`, which is the source application and the source object it reads.
    template_id: &'static str,
    /// `SourceName`: the application the object comes from.
    source_name: &'static str,
    /// `SourceObject`: the object of that application the template reads.
    source_object: &'static str,
    /// `AllowProfileCreation`: set for a template whose object IDENTIFIES a person, so an
    /// object that matches no profile has a profile to create; unset for one that records
    /// an activity, an order or an asset, which attaches to a profile already held.
    allow_profile_creation: bool,
    /// `SourceLastUpdatedTimestampFormat`: the format the source application writes its
    /// own last-updated timestamp in, as a `SimpleDateFormat` pattern.
    timestamp_format: &'static str,
    /// The template's `Fields`: the field's name in the source object, the member of the
    /// standard profile model it maps onto (the part after `_profile.`), and its
    /// `ContentType`.
    fields: &'static [(&'static str, &'static str, &'static str)],
    /// The template's `Keys`: the key's name, its `StandardIdentifiers`, and the fields it
    /// reads its values out of.
    keys: &'static [(&'static str, &'static [&'static str], &'static [&'static str])],
}

/// One catalog entry as a template.
fn built_template(spec: &TemplateSpec) -> ObjectTypeTemplate {
    ObjectTypeTemplate {
        template_id: spec.template_id.to_string(),
        source_name: spec.source_name.to_string(),
        source_object: spec.source_object.to_string(),
        allow_profile_creation: spec.allow_profile_creation,
        store_only: false,
        source_last_updated_timestamp_format: Some(spec.timestamp_format.to_string()),
        fields: spec
            .fields
            .iter()
            .map(|(field_name, member, content_type)| {
                (
                    (*field_name).to_string(),
                    ObjectTypeField {
                        source: Some(format!("{SOURCE_PREFIX}{field_name}")),
                        target: Some(format!("{}{member}", super::PROFILE_TARGET_PREFIX)),
                        content_type: Some((*content_type).to_string()),
                    },
                )
            })
            .collect(),
        keys: spec
            .keys
            .iter()
            .map(|(key_name, identifiers, field_names)| {
                (
                    (*key_name).to_string(),
                    vec![ObjectTypeKey {
                        standard_identifiers: Some(
                            identifiers
                                .iter()
                                .map(|identifier| (*identifier).to_string())
                                .collect(),
                        ),
                        field_names: Some(
                            field_names
                                .iter()
                                .map(|field_name| (*field_name).to_string())
                                .collect(),
                        ),
                    }],
                )
            })
            .collect(),
    }
}

/// The published templates, in `TemplateId` order.
///
/// The `_source` member names and the timestamp patterns are each source application's
/// own; the `_profile.` members are the standard profile model's
/// ([`super::apply_profile_target`] is what writes them), and the key names are this
/// service's predefined search keys ([`super::PREDEFINED_SEARCH_KEYS`]), so an object
/// ingested through a template is searchable by the key the API publishes for its source.
const TEMPLATE_CATALOG: &[TemplateSpec] = &[
    // The contact records of the contact centre: `_ctrContactId` is the predefined key
    // naming one contact, and the customer's endpoint is the number it reached the centre
    // from. The pair of templates differs only in whether a record that matches no profile
    // infers one, which is what the second identifier states.
    TemplateSpec {
        template_id: "CTR",
        source_name: "Connect",
        source_object: "ContactTraceRecord",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("ContactId", "Attributes.ContactId", super::CONTENT_TYPE_STRING),
            (
                "CustomerEndpoint.Address",
                "PhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
            (
                "SystemEndpoint.Address",
                "Attributes.SystemEndpoint",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "InitiationMethod",
                "Attributes.InitiationMethod",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["ContactId"]),
            ("_phone", &["PROFILE"], &["CustomerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "CTR-NoInferred",
        source_name: "Connect",
        source_object: "ContactTraceRecord",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("ContactId", "Attributes.ContactId", super::CONTENT_TYPE_STRING),
            (
                "CustomerEndpoint.Address",
                "PhoneNumber",
                CONTENT_TYPE_PHONE_NUMBER,
            ),
            (
                "SystemEndpoint.Address",
                "Attributes.SystemEndpoint",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "InitiationMethod",
                "Attributes.InitiationMethod",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_ctrContactId", &["UNIQUE"], &["ContactId"]),
            ("_phone", &["PROFILE"], &["CustomerEndpoint.Address"]),
        ],
    },
    TemplateSpec {
        template_id: "Marketo-Lead",
        source_name: "Marketo",
        source_object: "Lead",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss'Z'",
        fields: &[
            ("id", "Attributes.MarketoLeadId", super::CONTENT_TYPE_NUMBER),
            ("firstName", "FirstName", CONTENT_TYPE_NAME),
            ("lastName", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_marketoLeadId", &["UNIQUE"], &["id"]),
            ("_email", &["PROFILE"], &["email"]),
            ("_phone", &["SECONDARY"], &["phone"]),
        ],
    },
    TemplateSpec {
        template_id: "Salesforce-Account",
        source_name: "Salesforce",
        source_object: "Account",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            ("Id", "AccountNumber", super::CONTENT_TYPE_STRING),
            ("Name", "BusinessName", super::CONTENT_TYPE_STRING),
            ("Phone", "BusinessPhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            (
                "BillingPostalCode",
                "BillingAddress.PostalCode",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[("_salesforceAccountId", &["UNIQUE", "PROFILE"], &["Id"])],
    },
    TemplateSpec {
        template_id: "Salesforce-Asset",
        source_name: "Salesforce",
        source_object: "Asset",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            (
                "Id",
                "Attributes.SalesforceAssetId",
                super::CONTENT_TYPE_STRING,
            ),
            ("Name", "Attributes.AssetName", super::CONTENT_TYPE_STRING),
            (
                "SerialNumber",
                "Attributes.AssetSerialNumber",
                super::CONTENT_TYPE_STRING,
            ),
            ("AccountId", "AccountNumber", super::CONTENT_TYPE_STRING),
        ],
        keys: &[
            ("_salesforceAssetId", &["UNIQUE", "ASSET"], &["Id"]),
            ("_account", &["PROFILE"], &["AccountId"]),
        ],
    },
    TemplateSpec {
        template_id: "Salesforce-Contact",
        source_name: "Salesforce",
        source_object: "Contact",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            (
                "Id",
                "Attributes.SalesforceContactId",
                super::CONTENT_TYPE_STRING,
            ),
            ("FirstName", "FirstName", CONTENT_TYPE_NAME),
            ("LastName", "LastName", CONTENT_TYPE_NAME),
            ("Email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("Phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            ("MobilePhone", "MobilePhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            (
                "MailingPostalCode",
                "MailingAddress.PostalCode",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_salesforceContactId", &["UNIQUE"], &["Id"]),
            ("_email", &["PROFILE"], &["Email"]),
            ("_phone", &["SECONDARY"], &["Phone"]),
        ],
    },
    TemplateSpec {
        template_id: "Segment-Identify",
        source_name: "Segment",
        source_object: "Identify",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ss.SSSZ",
        fields: &[
            ("userId", "Attributes.SegmentUserId", super::CONTENT_TYPE_STRING),
            ("traits.firstName", "FirstName", CONTENT_TYPE_NAME),
            ("traits.lastName", "LastName", CONTENT_TYPE_NAME),
            ("traits.email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("traits.phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_segmentUserId", &["UNIQUE"], &["userId"]),
            ("_email", &["PROFILE"], &["traits.email"]),
        ],
    },
    TemplateSpec {
        template_id: "ServiceNow-Incident",
        source_name: "ServiceNow",
        source_object: "Incident",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd HH:mm:ss",
        fields: &[
            (
                "sys_id",
                "Attributes.ServiceNowIncidentId",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "number",
                "Attributes.ServiceNowIncidentNumber",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "short_description",
                "Attributes.ServiceNowIncidentDescription",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "caller_id",
                "Attributes.ServiceNowSystemId",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_serviceNowIncidentId", &["UNIQUE", "CASE"], &["sys_id"]),
            ("_serviceNowSystemId", &["PROFILE"], &["caller_id"]),
        ],
    },
    TemplateSpec {
        template_id: "ServiceNow-System_User",
        source_name: "ServiceNow",
        source_object: "System_User",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd HH:mm:ss",
        fields: &[
            (
                "sys_id",
                "Attributes.ServiceNowSystemId",
                super::CONTENT_TYPE_STRING,
            ),
            ("first_name", "FirstName", CONTENT_TYPE_NAME),
            ("last_name", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_serviceNowSystemId", &["UNIQUE"], &["sys_id"]),
            ("_email", &["PROFILE"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Shopify-Customer",
        source_name: "Shopify",
        source_object: "Customer",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ShopifyCustomerId", super::CONTENT_TYPE_NUMBER),
            ("first_name", "FirstName", CONTENT_TYPE_NAME),
            ("last_name", "LastName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
            (
                "default_address.zip",
                "Address.PostalCode",
                super::CONTENT_TYPE_STRING,
            ),
        ],
        keys: &[
            ("_shopifyCustomerId", &["UNIQUE"], &["id"]),
            ("_email", &["PROFILE"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Shopify-DraftOrder",
        source_name: "Shopify",
        source_object: "DraftOrder",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            (
                "id",
                "Attributes.ShopifyDraftOrderId",
                super::CONTENT_TYPE_NUMBER,
            ),
            (
                "customer.id",
                "Attributes.ShopifyCustomerId",
                super::CONTENT_TYPE_NUMBER,
            ),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            (
                "total_price",
                "Attributes.ShopifyDraftOrderTotal",
                super::CONTENT_TYPE_NUMBER,
            ),
        ],
        keys: &[
            ("_shopifyOrderId", &["UNIQUE", "ORDER"], &["id"]),
            ("_shopifyCustomerId", &["PROFILE"], &["customer.id"]),
            ("_email", &["SECONDARY"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Shopify-Order",
        source_name: "Shopify",
        source_object: "Order",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ShopifyOrderId", super::CONTENT_TYPE_NUMBER),
            (
                "customer.id",
                "Attributes.ShopifyCustomerId",
                super::CONTENT_TYPE_NUMBER,
            ),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            (
                "total_price",
                "Attributes.ShopifyOrderTotal",
                super::CONTENT_TYPE_NUMBER,
            ),
        ],
        keys: &[
            ("_shopifyOrderId", &["UNIQUE", "ORDER"], &["id"]),
            ("_shopifyCustomerId", &["PROFILE"], &["customer.id"]),
            ("_email", &["SECONDARY"], &["email"]),
        ],
    },
    TemplateSpec {
        template_id: "Zendesk-Ticket",
        source_name: "Zendesk",
        source_object: "Ticket",
        allow_profile_creation: false,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ZendeskTicketId", super::CONTENT_TYPE_NUMBER),
            (
                "subject",
                "Attributes.ZendeskTicketSubject",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "status",
                "Attributes.ZendeskTicketStatus",
                super::CONTENT_TYPE_STRING,
            ),
            (
                "requester_id",
                "Attributes.ZendeskUserId",
                super::CONTENT_TYPE_NUMBER,
            ),
        ],
        keys: &[
            ("_zendeskTicketId", &["UNIQUE", "CASE"], &["id"]),
            ("_zendeskUserId", &["PROFILE"], &["requester_id"]),
        ],
    },
    TemplateSpec {
        template_id: "Zendesk-User",
        source_name: "Zendesk",
        source_object: "User",
        allow_profile_creation: true,
        timestamp_format: "yyyy-MM-dd'T'HH:mm:ssZ",
        fields: &[
            ("id", "Attributes.ZendeskUserId", super::CONTENT_TYPE_NUMBER),
            (
                "external_id",
                "Attributes.ZendeskExternalId",
                super::CONTENT_TYPE_STRING,
            ),
            ("name", "Attributes.ZendeskUserName", CONTENT_TYPE_NAME),
            ("email", "EmailAddress", CONTENT_TYPE_EMAIL_ADDRESS),
            ("phone", "PhoneNumber", CONTENT_TYPE_PHONE_NUMBER),
        ],
        keys: &[
            ("_zendeskUserId", &["UNIQUE"], &["id"]),
            ("_email", &["PROFILE"], &["email"]),
            ("_zendeskExternalId", &["SECONDARY"], &["external_id"]),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry of the catalog is one the API can serve and one an ingest can read: its
    /// identity is within the modelled constraints of `TemplateId`, `SourceName` and
    /// `SourceObject` (`name`, len 1..64, pattern `^[a-zA-Z0-9_-]+$`), every key reads
    /// fields the template defines, and every field maps onto a member of the standard
    /// profile model.
    #[test]
    fn every_published_template_is_servable_and_readable() {
        let admitted = |text: &str| {
            !text.is_empty()
                && text.len() <= 64
                && text
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character))
        };

        for template in object_type_templates() {
            let case = template.template_id.clone();
            for (member, value) in [
                ("TemplateId", &template.template_id),
                ("SourceName", &template.source_name),
                ("SourceObject", &template.source_object),
            ] {
                assert!(
                    admitted(value),
                    "case {case:?}: {member} {value:?} is outside the modelled constraints \
                     of `name`"
                );
            }
            assert!(
                !template.fields.is_empty() && !template.keys.is_empty(),
                "case {case:?}: a template supplies the fields and keys a definition \
                 built from it leaves unset, got {:?} and {:?}",
                template.fields,
                template.keys
            );
            for (key_name, definitions) in &template.keys {
                for definition in definitions {
                    for field_name in definition.field_names.iter().flatten() {
                        assert!(
                            template.fields.contains_key(field_name),
                            "case {case:?}: key {key_name:?} reads field {field_name:?}, \
                             which the template does not define: {:?}",
                            template.fields
                        );
                    }
                }
            }
            for (field_name, field) in &template.fields {
                let target = field.target.clone().unwrap_or_default();
                let mut profile = crate::ops::types::Profile::default();
                assert!(
                    super::super::apply_profile_target(
                        &mut profile,
                        &target,
                        "a value".to_string(),
                    ),
                    "case {case:?}: field {field_name:?} targets {target:?}, which is no \
                     member of the standard profile model"
                );
                assert_eq!(
                    field.source.as_deref(),
                    Some(format!("{SOURCE_PREFIX}{field_name}").as_str()),
                    "case {case:?}: field {field_name:?} must read its own name out of \
                     the source object, got {:?}",
                    field.source
                );
            }
        }
    }

    /// The catalog is walked in `TemplateId` order, which is what makes one page of the
    /// listing resume where the previous page stopped, and it publishes each identifier
    /// once.
    #[test]
    fn the_catalog_is_ordered_by_template_id_and_lists_each_one_once() {
        let listed: Vec<String> = object_type_templates()
            .iter()
            .map(|template| template.template_id.clone())
            .collect();
        let mut sorted = listed.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            listed, sorted,
            "the catalog must be in TemplateId order with no identifier twice"
        );
    }

    /// A template the catalog lists is resolvable by its identifier, and one it does not
    /// list resolves to nothing — the difference the template operations answer 404 on.
    #[test]
    fn only_a_published_identifier_resolves_to_a_template() {
        for template in object_type_templates() {
            let resolved = object_type_template(&template.template_id);
            assert_eq!(
                resolved.map(|found| found.template_id),
                Some(template.template_id.clone()),
                "case {:?}: a listed template must resolve by its own identifier",
                template.template_id
            );
        }
        for unpublished in [
            "Salesforce",
            "salesforce-account",
            "Salesforce-Account-2",
            "Zendesk-Organization",
            "_",
        ] {
            assert!(
                object_type_template(unpublished).is_none(),
                "case {unpublished:?}: an identifier the catalog does not list must \
                 resolve to no template"
            );
        }
    }
}
