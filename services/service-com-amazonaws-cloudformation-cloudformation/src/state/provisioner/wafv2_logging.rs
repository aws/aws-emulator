// SPDX-License-Identifier: CC0-1.0

//! The LOGGING CONFIGURATION a stack declares in front of one of AWS WAF's web ACLs:
//! `AWS::WAFv2::LoggingConfiguration`, stored in that service itself through its own
//! `PutLoggingConfiguration`, read back through `GetLoggingConfiguration` and removed by
//! `DeleteLoggingConfiguration`. One file of [`super`]'s per-type arms, dispatched to by its
//! `Provisioner`, beside the four WAFv2 ENTITY types and the web ACL association
//! ([`super::application_services::wafv2_resources`]).
//!
//! ## What the type is
//!
//! A logging configuration is no entity of AWS WAF's own: it "defines an association between
//! logging destinations and a web ACL resource, for logging from WAF"
//! (`smithy_query(query="shape",shape="LoggingConfiguration",
//! model_path="services/service-com-amazonaws-wafv2-awswaf-20190729/smithy-model/\
//! com-amazonaws-wafv2-awswaf-20190729.json")`), and that service mints no identifier for one
//! — `PutLoggingConfiguration` stores it, `GetLoggingConfiguration` reads it and
//! `DeleteLoggingConfiguration` removes it, each addressing it by the `ResourceArn` of the web
//! ACL it is in front of, there being at most one configuration per web ACL per log scope
//! ("you can define one logging destination per web ACL"). So what identifies the
//! configuration is the web ACL it logs for, which is this resource's physical id
//! ([`WAFV2_LOGGING_CONFIGURATION_IDENTITY`]) and what its `Ref` returns; a declaration naming
//! another web ACL asks for a DIFFERENT configuration and replaces the resource.
//!
//! ## What is sent
//!
//! The type's properties ARE the members of the `LoggingConfiguration` the put takes, under
//! exactly the same names, so the evaluated property document goes through as the template
//! wrote it ([`wafv2_logging_configuration`]) — a `ResourceArn` resolved from the web ACL of
//! the same stack therefore carries the ARN AWS WAF minted for it, which no naming rule could
//! have computed.
//!
//! Nothing here judges a declared value: a destination whose name does not carry the prefix
//! WAF delivers under, one the service that owns it holds nothing for, a redacted field that
//! is not one of the components WAF redacts and a `ResourceArn` naming no web ACL are each
//! that service's own refusal, which fails the RESOURCE and rolls the stack back rather than
//! publishing logging nothing delivers.

use super::*;

/// The resource type this module provisions (the WAFv2 model: `cloudFormationName: WAFv2`).
pub(in crate::state) const WAFV2_LOGGING_CONFIGURATION: &str =
    "AWS::WAFv2::LoggingConfiguration";

/// The property that names the web ACL the configuration logs for, which is also the member
/// every one of the three calls addresses a configuration by: "the Amazon Resource Name (ARN)
/// of the web ACL that you want to associate with `LogDestinationConfigs`"
/// (`LoggingConfiguration$ResourceArn`, `@required`).
pub(in crate::state) const WAFV2_LOGGING_RESOURCE_ARN: &str = "ResourceArn";

/// The properties whose values ARE this resource's physical id: the web ACL alone, there
/// being at most one configuration per web ACL ([`WAFV2_LOGGING_RESOURCE_ARN`]).
pub(in crate::state) const WAFV2_LOGGING_CONFIGURATION_IDENTITY: &[&str] =
    &[WAFV2_LOGGING_RESOURCE_ARN];

/// The remaining members of a `LoggingConfiguration`, which the type declares under the same
/// names: the destinations the records are delivered to (`@required`), the request components
/// kept out of the logs, the filtering of which records are kept, and the two members that say
/// what KIND of logging this is and who owns the configuration.
const WAFV2_LOG_DESTINATION_CONFIGS: &str = "LogDestinationConfigs";
const WAFV2_REDACTED_FIELDS: &str = "RedactedFields";
const WAFV2_LOGGING_FILTER: &str = "LoggingFilter";
const WAFV2_LOG_TYPE: &str = "LogType";
const WAFV2_LOG_SCOPE: &str = "LogScope";

/// The one member of a stored configuration that is not a property a declaration may state:
/// "indicates whether the logging configuration was created by Firewall Manager"
/// (`LoggingConfiguration$ManagedByFirewallManager`), which the type publishes as a return
/// value — so it is reported as an attribute of the resource rather than sent.
const WAFV2_MANAGED_BY_FIREWALL_MANAGER: &str = "ManagedByFirewallManager";

/// The return values this type publishes that are BOOLEAN-valued, which is that one member:
/// `LoggingConfiguration$ManagedByFirewallManager` is a boolean in AWS WAF's own model and in
/// the resource type's schema alike, so a declaration that feeds it into a boolean property of
/// another resource feeds a boolean
/// ([`crate::state::template::published_boolean_attribute_names`] keys the typing on this).
pub(in crate::state) const WAFV2_LOGGING_BOOLEAN_ATTRIBUTES: &[&str] =
    &[WAFV2_MANAGED_BY_FIREWALL_MANAGER];

/// Every property the type publishes, which is what a declaration may state: a property no arm
/// here maps onto the put's own request is refused rather than dropped silently.
pub(in crate::state) const WAFV2_LOGGING_CONFIGURATION_PROPERTIES: &[&str] = &[
    WAFV2_LOGGING_FILTER,
    WAFV2_LOG_DESTINATION_CONFIGS,
    WAFV2_LOG_SCOPE,
    WAFV2_LOG_TYPE,
    WAFV2_REDACTED_FIELDS,
    WAFV2_LOGGING_RESOURCE_ARN,
];

/// The three calls a logging configuration's deployment makes, as the WAFv2 model names them.
const WAFV2_PUT_LOGGING_CONFIGURATION: &str = "PutLoggingConfiguration";
const WAFV2_GET_LOGGING_CONFIGURATION: &str = "GetLoggingConfiguration";
const WAFV2_DELETE_LOGGING_CONFIGURATION: &str = "DeleteLoggingConfiguration";

/// The member both the put's request and every answer carry the configuration itself under.
const WAFV2_LOGGING_CONFIGURATION_MEMBER: &str = "LoggingConfiguration";

/// What every ARN begins with, which is how the record's own identity is told apart from an id
/// stamped before the web ACL's ARN was known ([`wafv2_logging_configuration_key`]). Written
/// here as the arms beside this one write it, the prefix being three characters of the ARN
/// form rather than a value of any service's.
const ARN_PREFIX: &str = "arn:";

/// Start the web ACL an `AWS::WAFv2::LoggingConfiguration` names logging into the destinations
/// it declares, so a client that deployed the stack reads the configuration back with
/// `GetLoggingConfiguration` and the records of that web ACL really arrive there.
///
/// The physical id is computed again HERE, from the document the call was made with, for the
/// reason the web ACL association's create records: the declaration was resolved before AWS
/// WAF had minted the web ACL's ARN, so the id stamped on the record at resolve time can carry
/// the stand-in the naming rules computed, while the configuration this resource really put is
/// in front of the web ACL the re-pointed document names.
///
/// `ManagedByFirewallManager` is reported as the resource's attribute from what the put
/// answered: it is the one member of a stored configuration a declaration does not state, and
/// Firewall Manager cannot reach this emulator, so the value is that service's to report
/// rather than this module's to assume.
pub(super) async fn create_wafv2_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, WAFV2_LOGGING_CONFIGURATION_PROPERTIES)?;
    let answered = put_wafv2_logging_configuration(ctx, region, &resource.properties).await?;
    let stored = reported_member(&answered, WAFV2_LOGGING_CONFIGURATION_MEMBER);
    Ok(Created {
        physical_resource_id: super::template::composite_identity(
            &resource.resource_type,
            &resource.properties,
        ),
        attributes: reported_attributes(
            &stored,
            &[(
                WAFV2_MANAGED_BY_FIREWALL_MANAGER,
                WAFV2_MANAGED_BY_FIREWALL_MANAGER,
            )],
        ),
    })
}

/// Apply a CHANGED declaration to the configuration the stack already put, through the same
/// `PutLoggingConfiguration` the create made: that call "completely replaces any mutable
/// specifications that you already have for a logging configuration with the ones that you
/// provide to this call", so it is this type's update as well as its create.
///
/// The web ACL is not among the members a changed declaration can move: a declaration naming
/// another one asks for a different configuration, which replaces the resource
/// ([`super::template::composite_identity_properties`] makes every part of a composite
/// identity create-only).
pub(super) async fn update_wafv2_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        WAFV2_LOGGING_CONFIGURATION_PROPERTIES,
    )?;
    put_wafv2_logging_configuration(ctx, region, declared).await?;
    Ok(Created::default())
}

/// Stop the web ACL logging again, addressed by the ARN the configuration was put under and
/// the log scope it was put in.
///
/// A web ACL that carries no configuration there — including one whose configuration this call
/// already deleted — is already in the state the delete asks for, which AWS WAF reports as the
/// resource that doesn't exist; that is judged on its own not-found CODE and never on a
/// message.
pub(super) async fn delete_wafv2_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let request = wafv2_logging_configuration_key(resource)?;
    match call_wafv2(ctx, region, WAFV2_DELETE_LOGGING_CONFIGURATION, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == WAFV2_NONEXISTENT_ITEM => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The configuration as AWS WAF reports it, for drift detection: the document
/// `GetLoggingConfiguration` answers carries every member under exactly the name the type's
/// properties have, so it is the actual configuration the declared one is compared against.
///
/// A web ACL AWS WAF holds no configuration for answers that service's not-found code, which
/// for a READ is the resource having been deleted.
pub(super) async fn describe_wafv2_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let request = wafv2_logging_configuration_key(resource)?;
    match call_wafv2(ctx, region, WAFV2_GET_LOGGING_CONFIGURATION, &request).await {
        Ok(answered) => Ok(Some(reported_member(
            &answered,
            WAFV2_LOGGING_CONFIGURATION_MEMBER,
        ))),
        Err(refusal) if refusal.code == WAFV2_NONEXISTENT_ITEM => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The one call both the create and the update make: the declared configuration stored in
/// front of the web ACL its own `ResourceArn` names.
async fn put_wafv2_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
) -> Result<Value, Refusal> {
    let mut request = Map::new();
    request.insert(
        WAFV2_LOGGING_CONFIGURATION_MEMBER.to_string(),
        wafv2_logging_configuration(declared),
    );
    call_wafv2(
        ctx,
        region,
        WAFV2_PUT_LOGGING_CONFIGURATION,
        &Value::Object(request),
    )
    .await
}

/// The `LoggingConfiguration` a declaration IS: its properties are that shape's own members,
/// named identically on both sides, so the document goes through as the template wrote it with
/// the one member no declaration states left out ([`WAFV2_MANAGED_BY_FIREWALL_MANAGER`], which
/// is the service's to report).
///
/// A declaration leaving out a member the shape REQUIRES reaches the put without it, and that
/// operation's own validation is what refuses it — this module stands in for nothing a
/// template did not declare.
fn wafv2_logging_configuration(declared: &Value) -> Value {
    let mut configuration = declared.as_object().cloned().unwrap_or_default();
    configuration.remove(WAFV2_MANAGED_BY_FIREWALL_MANAGER);
    Value::Object(configuration)
}

/// The values the read and the delete address one configuration by: the web ACL it is in front
/// of, which is this resource's physical id, and the log scope and log type the declaration
/// states.
///
/// The ARN is taken from the record's own identity rather than from the declaration, because
/// that identity is what the configuration was really put under; a record whose id is not an
/// ARN at all — one stamped before the web ACL's own ARN was known — falls back to the
/// declared property, and a declaration carrying neither is refused by this crate rather than
/// addressing a configuration of some other web ACL.
///
/// The two optional members travel only where the declaration states them, so a configuration
/// put under the defaults the model declares (`LogType: WAF_LOGS`, `LogScope: CUSTOMER`) is
/// addressed exactly as the put addressed it.
fn wafv2_logging_configuration_key(resource: &StoredResource) -> Result<Value, Refusal> {
    let resource_arn = match resource.physical_resource_id.starts_with(ARN_PREFIX) {
        true => resource.physical_resource_id.clone(),
        false => required_property(resource, WAFV2_LOGGING_RESOURCE_ARN)?,
    };
    let mut key = Map::new();
    key.insert(
        WAFV2_LOGGING_RESOURCE_ARN.to_string(),
        Value::String(resource_arn),
    );
    for member in [WAFV2_LOG_TYPE, WAFV2_LOG_SCOPE] {
        if let Some(declared) = property(resource, member) {
            key.insert(member.to_string(), Value::String(declared));
        }
    }
    Ok(Value::Object(key))
}
