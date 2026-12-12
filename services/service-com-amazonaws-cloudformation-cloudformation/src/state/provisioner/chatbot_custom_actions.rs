// SPDX-License-Identifier: CC0-1.0

//! The AWS CHATBOT CUSTOM ACTION a stack declares: `AWS::Chatbot::CustomAction`, created in AWS
//! Chatbot itself through that service's own `CreateCustomAction`, read back through
//! `GetCustomAction`, changed by `UpdateCustomAction` and removed by `DeleteCustomAction`.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! A custom action is a document stored UNDER A NAME and addressed by the ARN that name is
//! carried in: "the name of the custom action. This name is included in the Amazon Resource
//! Name (ARN)" (`CreateCustomAction$ActionName`), and the read, the update and the delete each
//! take that `CustomActionArn` as their one identifying member. AWS Chatbot mints no identifier
//! of its own for one, so the identity CLOUDFORMATION holds for the resource — the type's own
//! primary identifier, which its `Ref` returns and its `CustomActionArn` return value carries
//! ([`super::template::CHATBOT_CUSTOM_ACTION`]) — is exactly the ARN that service stores the
//! action under, and every call this module makes is addressed by the physical id itself.
//!
//! That ARN carries NO region: a custom action is account-scoped
//! ([`super::template::CHATBOT_ACCOUNT_SCOPED_REGION`] records why), so one `ActionName` is one
//! action for the whole account whichever Region the stack is deployed in. The calls are still
//! signed for the stack's Region, as every other arm's are, because the credential scope is
//! what routes them.
//!
//! A changed declaration is applied in place where that service's own update takes it: AWS
//! Chatbot's `UpdateCustomAction` carries the action's `Definition`, its `AliasName` and its
//! `Attachments` beside the ARN, so those three change on the action the stack already created,
//! while a declaration restating the `ActionName` asks for a different action and replaces the
//! resource ([`super::template::name_is_create_only`] holds for this type, the name being the
//! identity).

use super::*;

/// AWS Chatbot's signing name, from its own model (`sigv4Name: chatbot`, which is also its
/// `awsService.arnNamespace`). It speaks `restJson1`, so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
const CHATBOT_SIGNING_NAME: &str = "chatbot";

/// The operations this module calls, as AWS Chatbot's own model names them.
const CREATE_CUSTOM_ACTION: &str = "CreateCustomAction";
const GET_CUSTOM_ACTION: &str = "GetCustomAction";
const UPDATE_CUSTOM_ACTION: &str = "UpdateCustomAction";
const DELETE_CUSTOM_ACTION: &str = "DeleteCustomAction";

/// The URI bindings of those four calls — each a `POST` to a path of its own
/// (`smithy_query(query="operation",
/// operation="CreateCustomAction,GetCustomAction,UpdateCustomAction,DeleteCustomAction",
/// model_path="services/service-com-amazonaws-chatbot-wheatleyorchestration-20171011/\
/// smithy-model/com-amazonaws-chatbot-wheatleyorchestration-20171011.json")`).
const CREATE_CUSTOM_ACTION_URI: &str = "/create-custom-action";
const GET_CUSTOM_ACTION_URI: &str = "/get-custom-action";
const UPDATE_CUSTOM_ACTION_URI: &str = "/update-custom-action";
const DELETE_CUSTOM_ACTION_URI: &str = "/delete-custom-action";

/// The member `CreateCustomAction` answers the ARN it stored the action under, and the member
/// every later call on one addresses it by (`GetCustomActionRequest$CustomActionArn` and its
/// siblings).
const CUSTOM_ACTION_ARN_MEMBER: &str = "CustomActionArn";

/// The member `GetCustomAction` reports the stored action itself under, whose members are the
/// properties the type declares.
const REPORTED_CUSTOM_ACTION: &str = "CustomAction";

/// The properties this type declares, which are the members of its creating call spelled
/// identically on both sides: the action's `ActionName`, the `AliasName` it is invoked by in a
/// chat channel, the `Attachments` that decide when its button is shown, the `Definition`
/// carrying the command to run, and the action's `Tags`.
const ACTION_NAME_PROPERTY: &str = "ActionName";
const ALIAS_NAME_PROPERTY: &str = "AliasName";
const ATTACHMENTS_PROPERTY: &str = "Attachments";
const DEFINITION_PROPERTY: &str = "Definition";
const TAGS_PROPERTY: &str = "Tags";

/// The declared properties this layer applies — every property the type publishes, so a
/// declaration asking for something this arm does not carry onto the create is refused
/// ([`refuse_unmapped_properties`]) rather than reported as applied by nothing.
const CUSTOM_ACTION_PROPERTIES: &[&str] = &[
    ACTION_NAME_PROPERTY,
    ALIAS_NAME_PROPERTY,
    ATTACHMENTS_PROPERTY,
    DEFINITION_PROPERTY,
    TAGS_PROPERTY,
];

/// The members `CreateCustomAction` takes straight from the declaration, each spelled the same
/// on both sides: the type's properties are that call's members
/// (`CreateCustomAction$ActionName`, `$AliasName`, `$Attachments`, `$Definition`), so a nested
/// definition or attachment travels exactly as the template resolved it.
const CREATED_MEMBERS: &[&str] = &[
    ACTION_NAME_PROPERTY,
    ALIAS_NAME_PROPERTY,
    ATTACHMENTS_PROPERTY,
    DEFINITION_PROPERTY,
];

/// ...and the members `UpdateCustomAction` takes, which are those three BESIDE the name: that
/// call carries the `Definition`, the `AliasName` and the `Attachments` of an action it
/// addresses by ARN, and no member renaming it.
const UPDATED_MEMBERS: &[&str] = &[
    ALIAS_NAME_PROPERTY,
    ATTACHMENTS_PROPERTY,
    DEFINITION_PROPERTY,
];

/// The member names AWS Chatbot's own `Tag` shape spells a tag's key and value with
/// (`Tag{TagKey, TagValue}`), which is neither of the two spellings
/// [`UPPER_CASED_TAG`]/[`LOWER_CASED_TAG`] carry.
const CHATBOT_TAG: (&str, &str) = ("TagKey", "TagValue");

/// The error code AWS Chatbot answers for a custom action this account holds none of — the
/// modelled 404 of its read, its update and its delete — judged on the CODE and never on a
/// message carrying the request's own values.
const CHATBOT_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// Create the custom action an `AWS::Chatbot::CustomAction` declares, so a client that deployed
/// the stack finds the action in AWS Chatbot's own `ListCustomActions` and reads its command
/// back through `GetCustomAction` — rather than reading nothing back for it.
///
/// The action is recorded in the service that OWNS it, so everything the declaration states is
/// judged by AWS Chatbot exactly as it is for a client's own call: a name the account already
/// holds an action under is that service's 409, a command text or an attachment outside its
/// published bounds its 400, and an account already at its action limit its 403 — each failing
/// the RESOURCE and rolling the stack back rather than publishing an ARN for an action nothing
/// holds.
///
/// What the stack publishes for the resource is what the naming rules already computed from the
/// declaration — the action's ARN, which is both the `Ref` and the `CustomActionArn`
/// attribute — because that is the very ARN this create answers: the name is what AWS Chatbot
/// keys an action by, so nothing of the identity is that service's to mint. The answered ARN is
/// still read, so a create that reported none is a FAILED resource rather than one publishing
/// an identifier nothing confirmed.
pub(super) async fn create_chatbot_custom_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, CUSTOM_ACTION_PROPERTIES)?;
    let mut request = declared_request(&resource.properties, CREATED_MEMBERS);
    // `Tags` is a `@length(min: 0, max: 200)` list on that call, so an empty set is inside the
    // model — but a resource with no tags at all sends no member, as every other arm does.
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_PROPERTY.to_string(), tags_as_list(&tags, CHATBOT_TAG));
    }
    let answered = call_rest_json_named(
        ctx,
        CHATBOT_SIGNING_NAME,
        region,
        CREATE_CUSTOM_ACTION,
        "POST",
        CREATE_CUSTOM_ACTION_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(custom_action_arn) = reported_text(&answered, CUSTOM_ACTION_ARN_MEMBER) else {
        // The create answered 2xx without the ARN its output REQUIRES. Nothing addresses a
        // custom action by an identity nothing confirmed, so this is reported as a failure
        // rather than recorded as a resource whose handle was only computed here.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_CUSTOM_ACTION} answered no {CUSTOM_ACTION_ARN_MEMBER}"),
        });
    };
    let mut attributes = BTreeMap::new();
    attributes.insert(
        template::CHATBOT_CUSTOM_ACTION_ARN_ATTRIBUTE.to_string(),
        custom_action_arn.clone(),
    );
    Ok(Created {
        physical_resource_id: Some(custom_action_arn),
        attributes,
    })
}

/// Apply a CHANGED declaration to the custom action the stack already created, through that
/// service's own `UpdateCustomAction`: it carries the action's `Definition`, its `AliasName` and
/// its `Attachments` beside the ARN that addresses it, which are every property of this type
/// but the name and the tags.
///
/// The NAME is not among them — a declaration stating another name asks for a different action,
/// which replaces the resource — so the update is addressed by the ARN the action was created
/// under, which is this resource's physical id. A declaration that drops the `AliasName` or the
/// `Attachments` sends neither member, which is how that call clears them: the update carries
/// the action's whole configuration, so a member it does not carry is a member the action no
/// longer has.
pub(super) async fn update_chatbot_custom_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = declared_request(declared, UPDATED_MEMBERS);
    request.insert(
        CUSTOM_ACTION_ARN_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    call_rest_json_named(
        ctx,
        CHATBOT_SIGNING_NAME,
        region,
        UPDATE_CUSTOM_ACTION,
        "POST",
        UPDATE_CUSTOM_ACTION_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    // The update answers the ARN it addressed and nothing else, so the resource keeps the
    // identity and the attribute it already publishes.
    Ok(Created::default())
}

/// Delete the custom action a stack created, addressed by the ARN it was created under — this
/// resource's physical id. An action AWS Chatbot no longer holds (its modelled
/// `ResourceNotFoundException`) is already in the state the delete asks for.
pub(super) async fn delete_chatbot_custom_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        CHATBOT_SIGNING_NAME,
        region,
        DELETE_CUSTOM_ACTION,
        "POST",
        DELETE_CUSTOM_ACTION_URI,
        Some(&custom_action_handle(physical_resource_id)),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == CHATBOT_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The action's configuration as AWS Chatbot reports it, for drift detection: its own
/// `GetCustomAction`, which reports the action under the ARN it is stored by. An action that
/// service no longer holds (its modelled `ResourceNotFoundException`) was deleted, which is
/// what `None` reports.
///
/// The members that answer ARE the type's properties, spelled identically, so the reported
/// action is handed to the comparison as the property document it already is — the name, the
/// alias, the definition and the attachments. Its `Tags` are not reported, for the reason every
/// arm here leaves them out: the type publishes them as a `[{Key, Value}]` list, this read
/// carries none, and a property the actual document does not carry is not evidence of anything
/// ([`super::drift`]).
pub(super) async fn describe_chatbot_custom_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let answered = match call_rest_json_named(
        ctx,
        CHATBOT_SIGNING_NAME,
        region,
        GET_CUSTOM_ACTION,
        "POST",
        GET_CUSTOM_ACTION_URI,
        Some(&custom_action_handle(physical_resource_id)),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == CHATBOT_RESOURCE_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let reported = answered.get(REPORTED_CUSTOM_ACTION).cloned();
    let mut actual = Map::new();
    for property in [
        ACTION_NAME_PROPERTY,
        ALIAS_NAME_PROPERTY,
        ATTACHMENTS_PROPERTY,
        DEFINITION_PROPERTY,
    ] {
        if let Some(value) = reported.as_ref().and_then(|action| action.get(property)) {
            actual.insert(property.to_string(), value.clone());
        }
    }
    Ok(Some(Value::Object(actual)))
}

/// The request a call on ONE custom action is addressed by: the single member every such call
/// takes, carrying the ARN the action is stored under.
fn custom_action_handle(custom_action_arn: &str) -> Value {
    let mut request = Map::new();
    request.insert(
        CUSTOM_ACTION_ARN_MEMBER.to_string(),
        Value::String(custom_action_arn.to_string()),
    );
    Value::Object(request)
}

#[cfg(test)]
mod tests {
    /// A type this file provisions is a type a template may DECLARE: a provisioned type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arms below.
    #[test]
    fn the_custom_action_type_is_recognized_and_provisioned() {
        let resource_type = crate::state::template::CHATBOT_CUSTOM_ACTION;
        assert!(
            crate::state::resource_types::is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue of recognised types to carry it, it \
             does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(resource_type).is_some(),
            "case {resource_type:?}: expected a provisioner, got none"
        );
    }
}
