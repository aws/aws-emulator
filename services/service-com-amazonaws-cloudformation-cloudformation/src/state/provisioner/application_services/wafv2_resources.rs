// SPDX-License-Identifier: CC0-1.0

//! The AWS WAF (WAFv2) provisioning arms: the four ENTITY types a stack creates in that
//! service (`AWS::WAFv2::WebACL`, `::RuleGroup`, `::IPSet` and `::RegexPatternSet`), the
//! `AWS::WAFv2::WebACLAssociation` that puts one of those web ACLs in front of a protected
//! resource, and the walk that puts a declared document in the spelling each side of the
//! wire uses. One file of [`super`]'s per-type arms, re-exported there, so this service's
//! whole concern lives together.
//!
//! The logging configuration of a web ACL — `AWS::WAFv2::LoggingConfiguration` — is a
//! concern of its own beside these ([`crate::state::provisioner::wafv2_logging`]): it
//! declares no entity of AWS WAF's own and is stored by a put rather than a create.

use super::*;

/// WAF's signing name and `X-Amz-Target` prefix, from the WAFv2 model (`sigv4Name: wafv2`,
/// service shape `AWSWAF_20190729`), which speaks `awsJson1_1`.
pub(in crate::state) const WAFV2_SIGNING_NAME: &str = "wafv2";
pub(crate) const WAFV2_TARGET_PREFIX: &str = "AWSWAF_20190729";

/// The code WAF answers for an entity it does not hold (`WAFNonexistentItemException`: "WAF
/// couldn't perform the operation because your resource doesn't exist").
pub(crate) const WAFV2_NONEXISTENT_ITEM: &str = "WAFNonexistentItemException";

/// The code an answer of this service carries when the request could not be MADE at all — one
/// that left out a member the call cannot address or mint the entity without, the namespace it
/// lives in above all, which every one of these calls declares `@required`.
///
/// It is not one of AWS WAF's own modelled exceptions: the call never got as far as the entity,
/// so what the answer names is the REQUEST. Which `HandlerErrorCode` class the providers of
/// these types file such a refusal under is stated beside the rest of the per-type reporting
/// ([`Provisioner::handler_error_class`]), this being the code that decides it.
pub(crate) const WAFV2_UNMAKEABLE_CALL: &str = "ValidationException";

/// The member every WAFv2 create answers the created entity's high-level information under:
/// its name, the `Id` WAF assigned and the `ARN` WAF built, "that you provide to operations
/// like `AssociateWebACL`" (`WebACLSummary`, and the same shape per entity kind).
pub(crate) const WAFV2_SUMMARY: &str = "Summary";

/// The property a WAFv2 entity declares the namespace it lives in under, which every call
/// addressing one carries: "specifies whether this is for a global resource type, such as a
/// Amazon CloudFront distribution" — `CLOUDFRONT` or `REGIONAL` (`Scope`).
pub(crate) const WAFV2_SCOPE: &str = "Scope";

/// The statement whose search value is a BLOB on the wire, and the two spellings a template
/// declares that value in ([`wafv2_search_string_encoded`]).
pub(crate) const WAFV2_BYTE_MATCH_STATEMENT: &str = "ByteMatchStatement";
pub(crate) const WAFV2_SEARCH_STRING: &str = "SearchString";
pub(crate) const WAFV2_SEARCH_STRING_BASE64: &str = "SearchStringBase64";

/// The statements that name ANOTHER WAFv2 entity: "create an IPSet that specifies the
/// addresses you want to detect, then use the ARN of that set in this statement"
/// (`IPSetReferenceStatement`), and the same for a regex pattern set and a rule group.
///
/// Each takes the referenced entity's ARN under a REQUIRED member, and that member is the
/// one a rule tree spells differently on the two sides ([`wafv2_reference_arn`]).
pub(crate) const WAFV2_REFERENCE_STATEMENTS: &[&str] = &[
    "IPSetReferenceStatement",
    "RegexPatternSetReferenceStatement",
    "RuleGroupReferenceStatement",
];

/// The two spellings of that member: `ARN` is what the API declares
/// (`IPSetReferenceStatement$ARN`, `RegexPatternSetReferenceStatement$ARN`,
/// `RuleGroupReferenceStatement$ARN`, each `@required`), and `Arn` is what the resource
/// types write it as.
pub(crate) const WAFV2_REFERENCE_ARN: &str = "ARN";
pub(crate) const WAFV2_TEMPLATE_REFERENCE_ARN: &str = "Arn";

/// The member of a regex pattern set that holds its patterns, and the member of ONE pattern
/// that holds the expression itself.
///
/// `RegularExpressionList` is "the regular expression patterns in the set"
/// (`CreateRegexPatternSetRequest$RegularExpressionList`, `@required`), modelled a list of
/// `Regex` — a structure whose single member `RegexString` is "the string representing the
/// regular expression". The resource type declares the same property as a list of the
/// expressions THEMSELVES, so each declared pattern is the value of that member rather than a
/// structure of its own ([`wafv2_regular_expressions`]).
pub(crate) const WAFV2_REGULAR_EXPRESSION_LIST: &str = "RegularExpressionList";
pub(crate) const WAFV2_REGEX_STRING: &str = "RegexString";

/// Which side's spelling a WAFv2 document is in ([`wafv2_spelled`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Wafv2Spelling {
    /// The members as the API's own model declares them, which is what a call carries.
    Wire,
    /// The members as a resource type's properties write them, which is what a template
    /// declares and what a drift comparison reads.
    Template,
}

/// The calls one KIND of WAFv2 entity is created, read, CHANGED and deleted through.
///
/// The four types this emulator provisions differ only in these names: each `Create…` takes
/// the type's properties as its own members and answers a [`WAFV2_SUMMARY`], each `Get…`
/// answers the entity under its own member beside the `LockToken` that read marks its state
/// at, each `Update…` takes those same properties together with `Name`, `Scope`, `Id` and that
/// token, and each `Delete…` takes `Name`, `Scope`, `Id` and the token. So one create, read,
/// update and delete serve all four, and adding a WAFv2 type is a table entry.
pub(crate) struct Wafv2Calls {
    /// The operation that creates one.
    pub(crate) create: &'static str,
    /// The operation that reads one back.
    pub(crate) get: &'static str,
    /// The operation that applies a changed configuration to one that already exists.
    pub(crate) update: &'static str,
    /// The member `get` answers the entity under (`WebACL`, `IPSet`, …).
    pub(crate) entity: &'static str,
    /// The operation that deletes one.
    pub(crate) delete: &'static str,
    /// The members of the entity this type publishes as `Fn::GetAtt` return values BESIDE the
    /// name, the id and the ARN its create already answers — each named identically on both
    /// sides, and each a value only AWS WAF holds ([`wafv2_published_attributes`]). The empty
    /// list for a type that publishes none, which is then created with no read of its own.
    pub(crate) published: &'static [&'static str],
}

/// The capacity a web ACL's rules cost, which that service DERIVES from the rules it stored
/// ("the web ACL capacity units (WCUs) currently being used by this web ACL", `WebACL$Capacity`
/// — `CheckCapacity` is what a client prices a rule list with), and the prefix the labels a
/// rule of the entity adds all carry ("the label namespace prefix for this web ACL", built from
/// the account, the kind of entity and its name: `WebACL$LabelNamespace` and
/// `RuleGroup$LabelNamespace`).
const WAFV2_CAPACITY: &str = "Capacity";
const WAFV2_LABEL_NAMESPACE: &str = "LabelNamespace";

pub(crate) const WAFV2_WEB_ACL_CALLS: &Wafv2Calls = &Wafv2Calls {
    create: "CreateWebACL",
    get: "GetWebACL",
    update: "UpdateWebACL",
    entity: "WebACL",
    delete: "DeleteWebACL",
    published: &[WAFV2_CAPACITY, WAFV2_LABEL_NAMESPACE],
};

pub(crate) const WAFV2_RULE_GROUP_CALLS: &Wafv2Calls = &Wafv2Calls {
    create: "CreateRuleGroup",
    get: "GetRuleGroup",
    update: "UpdateRuleGroup",
    entity: "RuleGroup",
    delete: "DeleteRuleGroup",
    published: &[WAFV2_LABEL_NAMESPACE],
};

pub(crate) const WAFV2_IP_SET_CALLS: &Wafv2Calls = &Wafv2Calls {
    create: "CreateIPSet",
    get: "GetIPSet",
    update: "UpdateIPSet",
    entity: "IPSet",
    delete: "DeleteIPSet",
    published: &[],
};

pub(crate) const WAFV2_REGEX_PATTERN_SET_CALLS: &Wafv2Calls = &Wafv2Calls {
    create: "CreateRegexPatternSet",
    get: "GetRegexPatternSet",
    update: "UpdateRegexPatternSet",
    entity: "RegexPatternSet",
    delete: "DeleteRegexPatternSet",
    published: &[],
};

/// Create the WAFv2 entity a declaration of one of the four types describes, and answer the
/// identity WAF MINTED for it: the resource's physical id, which is the TRIPLE that type's
/// primary identifier is ([`super::template::wafv2_entity_identity`]), and the `ARN` WAF
/// built as the resource's `Arn`/`<Type>Arn` attributes beside the `Id` it assigned.
///
/// Those identifiers are WAF's to produce, not CloudFormation's to compute: a WAFv2 ARN is
/// `…:wafv2:<region>:<account>:<global|regional>/<kind>/<name>/<id>`, which carries the
/// scope the declaration asked for and the entity id that service assigned, so it can be
/// decomposed into the triple the API addresses an entity by. That is why it is read off
/// the create's own answer and reported back here: what the stack publishes for the
/// resource is what a client can hand straight to `AssociateWebACL`, a logging
/// configuration or a `Get…`, instead of a value that identifies nothing.
///
/// The NAME is the one WAF reports the entity under, falling back to the name the create was
/// made with; the SCOPE is the namespace the declaration states, which is a required member of
/// every one of these creates, so a create that answered success carried one.
///
/// The return values a type publishes that no create answers — a web ACL's `Capacity` and the
/// `LabelNamespace` of a web ACL or a rule group — are read off the entity that service now
/// reports ([`wafv2_published_attributes`]).
pub(crate) async fn create_wafv2_entity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
    calls: &'static Wafv2Calls,
) -> Result<Created, Refusal> {
    let request = wafv2_create_request(resource, propagated)?;
    let answered = call_wafv2(ctx, region, calls.create, &request).await?;
    let summary = reported_member(&answered, WAFV2_SUMMARY);
    let (Some(id), Some(arn)) = (
        summary.get("Id").and_then(scalar_text),
        summary.get("ARN").and_then(scalar_text),
    ) else {
        // The create answered success and identified nothing, so there is neither an id to
        // address the entity by nor an ARN to publish for it: not something this stack can
        // report as a created resource.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{} answered no Summary.Id or Summary.ARN", calls.create),
        });
    };
    let name = summary
        .get("Name")
        .and_then(scalar_text)
        .unwrap_or_else(|| declared_name(resource));
    let mut attributes: BTreeMap<String, String> =
        super::template::arn_attributes(&resource.resource_type, &arn)
            .into_iter()
            .collect();
    // The `Id`/`<Type>Id` the type publishes is the entity id itself — "the unique identifier
    // for the … You use this to … update and delete" — and not the composite the physical id
    // is, so it is reported here rather than being read off that id.
    attributes.extend(super::template::identity_attributes(
        &resource.resource_type,
        &id,
    ));
    attributes.extend(
        wafv2_published_attributes(ctx, region, &name, &id, resource, calls).await?,
    );
    Ok(Created {
        physical_resource_id: Some(wafv2_identity(resource, &name, &id)),
        attributes,
    })
}

/// The return values the type publishes that only AWS WAF holds, read off the entity that
/// service now reports ([`Wafv2Calls::published`]).
///
/// A web ACL publishes the `Capacity` its rules cost and the `LabelNamespace` its rules' labels
/// carry, and a rule group that namespace — none of which any create answers and none of which
/// a declaration states: the capacity is DERIVED from the rules that service stored and the
/// namespace is built from the account, the kind of entity and the name it was created under.
/// So they are read back from the entity by the triple the create just minted, and a type that
/// publishes no such value is created with no read at all.
///
/// A member the read does not carry contributes nothing ([`reported_attributes`]): what the
/// stack publishes for such an attribute is what that service said, never a value computed
/// here.
async fn wafv2_published_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    id: &str,
    resource: &StoredResource,
    calls: &'static Wafv2Calls,
) -> Result<BTreeMap<String, String>, Refusal> {
    if calls.published.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut request = Map::new();
    request.insert("Name".to_string(), Value::String(name.to_string()));
    request.insert("Id".to_string(), Value::String(id.to_string()));
    if let Some(scope) = property(resource, WAFV2_SCOPE) {
        request.insert(WAFV2_SCOPE.to_string(), Value::String(scope));
    }
    let answered = call_wafv2(ctx, region, calls.get, &Value::Object(request)).await?;
    let entity = reported_member(&answered, calls.entity);
    let published: Vec<(&str, &str)> = calls
        .published
        .iter()
        .map(|member| (*member, *member))
        .collect();
    Ok(reported_attributes(&entity, &published))
}

/// The member every WAFv2 update and delete carries the state the entity was last read at
/// under: "WAF uses the token to ensure that no changes have been made to the entity since you
/// last retrieved it" (`UpdateWebACLRequest$LockToken`, `@required`, and the same member on
/// every one of these types' updates and deletes).
const WAFV2_LOCK_TOKEN: &str = "LockToken";
/// Apply a CHANGED declaration to the WAFv2 entity the stack already created, through that
/// type's own `Update…` ([`Wafv2Calls::update`]), and answer the values the entity publishes
/// now that the change is in force.
///
/// Each of these updates "completely replaces the mutable specifications that you already have
/// for the [entity] with the ones that you provide to this call", taking the type's properties
/// as its own members under exactly the names the template writes them in — so the evaluated
/// property document goes through as it stands, with the three members that ADDRESS the entity
/// (its name, the scope it lives in and the `Id` AWS WAF assigned) taken from the identity that
/// service really minted ([`wafv2_entity_key`]) rather than from the declaration, and the
/// members whose spelling differs between the two sides put in the API's spelling
/// ([`wafv2_spelled`]).
///
/// The call carries the `LockToken` of the entity AS IT STANDS — "you provide the token to
/// operations like update and delete. WAF uses the token to ensure that no changes have been
/// made to the entity since you last retrieved it" — so the entity is read first and the token
/// that read answered is what the update is made with. An entity WAF no longer holds answers
/// that read with its own not-found refusal, which is what the stack reports: there is nothing
/// under that triple for an update to act on.
///
/// `Tags` travel separately, through that service's own tagging calls, because none of these
/// updates carries the member at all.
///
/// Nothing here judges the declared document: two rules claiming one name, a reference naming
/// no entity of the scope, a rule list past the per-web-ACL capacity ceiling are each AWS WAF's
/// own refusal of the call, and that refusal is what fails the resource — so what the stack
/// reports is the message and the code that service answered rather than an account of this
/// emulator.
pub(crate) async fn update_wafv2_entity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    calls: &'static Wafv2Calls,
) -> Result<Created, Refusal> {
    let key = wafv2_entity_key(resource);
    // Read through the call itself rather than through [`read_wafv2_entity`], so an entity
    // that service no longer holds stays ITS refusal: an update addressed at a triple nothing
    // holds has no resource to act on, and there is no lock token to make the call with either.
    let answered = call_wafv2(ctx, region, calls.get, &key).await?;
    let Some(lock_token) = answered.get(WAFV2_LOCK_TOKEN).and_then(scalar_text) else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{} answered no LockToken", calls.get),
        });
    };
    let spelled = wafv2_spelled(declared, 0, Wafv2Spelling::Wire)?;
    let mut request = spelled.as_object().cloned().unwrap_or_default();
    request.remove("Tags");
    if let Some(members) = key.as_object() {
        for (member, value) in members {
            request.insert(member.clone(), value.clone());
        }
    }
    request.insert(WAFV2_LOCK_TOKEN.to_string(), Value::String(lock_token));
    call_wafv2(ctx, region, calls.update, &Value::Object(request)).await?;
    // The values only AWS WAF holds follow from the document it now stores — a web ACL's
    // `Capacity` is DERIVED from the rules that service kept — so they are read off the entity
    // again, exactly as the create reads them.
    let name = key.get("Name").and_then(scalar_text).unwrap_or_default();
    let id = key.get("Id").and_then(scalar_text).unwrap_or_default();
    let attributes =
        wafv2_published_attributes(ctx, region, &name, &id, resource, calls).await?;
    Ok(Created::attributes(attributes))
}

/// The physical resource id of one WAFv2 entity: the triple its type's primary identifier is —
/// the name it was created under, the `Id` WAF assigned and the scope it lives in — joined the
/// way CloudFormation joins the parts of a composite identifier
/// ([`super::template::wafv2_entity_identity`]).
///
/// A declaration that states no `Scope` names no namespace to report one in, and WAF's own
/// validation of that required member is what refuses such a create — so the entity id alone
/// identifies an entity created without one, rather than a triple with a part this module
/// stood in for.
pub(super) fn wafv2_identity(resource: &StoredResource, name: &str, id: &str) -> String {
    match property(resource, WAFV2_SCOPE) {
        Some(scope) => super::template::wafv2_entity_identity(name, id, &scope),
        None => id.to_string(),
    }
}

/// Delete the WAFv2 entity a stack created.
///
/// The delete carries the `LockToken` of the entity as it stands — "you provide the token to
/// operations like update and delete. WAF uses the token to ensure that no changes have been
/// made to the entity since you last retrieved it" — so the entity is read first and the
/// token that read answered is what the delete is made with. One WAF no longer holds is
/// already in the state the delete asks for, judged on its own not-found CODE and never on a
/// message. One a protected resource is still associated with, or another entity still
/// references, is NOT deleted (`WAFAssociatedItemException`), and that refusal is what the
/// stack reports.
pub(crate) async fn delete_wafv2_entity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    calls: &'static Wafv2Calls,
) -> Result<(), Refusal> {
    let Some((_, lock_token)) = read_wafv2_entity(ctx, region, resource, calls).await? else {
        return Ok(());
    };
    let Some(lock_token) = lock_token else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{} answered no LockToken", calls.get),
        });
    };
    let mut request = wafv2_entity_key(resource);
    if let Some(members) = request.as_object_mut() {
        members.insert("LockToken".to_string(), Value::String(lock_token));
    }
    match call_wafv2(ctx, region, calls.delete, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == WAFV2_NONEXISTENT_ITEM => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The entity as WAF reports it, for drift detection. One it no longer holds was deleted.
///
/// The document the read answers carries the entity's members under exactly the names the
/// type's properties have (`Description`, `Rules`, `VisibilityConfig`, `Addresses`), so it
/// is the actual configuration the declared one is compared against — with each member
/// whose SPELLING differs between the two sides reported in both of the spellings a template
/// writes it in ([`wafv2_spelled`]), so an entity nobody changed is not
/// reported as modified whichever of them its declaration used.
pub(crate) async fn describe_wafv2_entity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    calls: &'static Wafv2Calls,
) -> Result<Option<Value>, Refusal> {
    let Some((entity, _)) = read_wafv2_entity(ctx, region, resource, calls).await? else {
        return Ok(None);
    };
    wafv2_spelled(&entity, 0, Wafv2Spelling::Template).map(Some)
}

/// One WAFv2 entity as its own `Get…` answers it, with the `LockToken` that read marked its
/// state at. `None` is WAF answering that it no longer holds the entity
/// ([`WAFV2_NONEXISTENT_ITEM`]).
pub(crate) async fn read_wafv2_entity(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    calls: &'static Wafv2Calls,
) -> Result<Option<(Value, Option<String>)>, Refusal> {
    let request = wafv2_entity_key(resource);
    match call_wafv2(ctx, region, calls.get, &request).await {
        Ok(answer) => {
            let lock_token = answer.get("LockToken").and_then(scalar_text);
            Ok(Some((reported_member(&answer, calls.entity), lock_token)))
        }
        Err(refusal) if refusal.code == WAFV2_NONEXISTENT_ITEM => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The `Create…` request a WAFv2 declaration is.
///
/// These types' properties ARE their create's own members, named identically on both sides
/// (`Scope`, `DefaultAction`, `Rules`, `VisibilityConfig`, `Addresses`,
/// `RegularExpressionList`, `Capacity`, `CustomResponseBodies`), so the evaluated property
/// document goes through as the template wrote it, with the one member CloudFormation
/// decides (the name) set on the way out and the tag list replaced by the set the resource is
/// to carry ([`tags_of`]) — WAF's `TagList` is `length 1..`, so a resource with no tag at all
/// carries the member not at all rather than an empty list.
///
/// The members whose SPELLING differs — a byte-match statement's search value and the ARN a
/// reference statement names another entity by — are put in the API's spelling on the way
/// out ([`wafv2_spelled`]).
pub(crate) fn wafv2_create_request(
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Value, Refusal> {
    let declared = wafv2_spelled(&resource.properties, 0, Wafv2Spelling::Wire)?;
    let mut request = declared.as_object().cloned().unwrap_or_default();
    request.insert("Name".to_string(), Value::String(declared_name(resource)));
    let tags = tags_of(&resource.properties, propagated);
    if tags.is_empty() {
        request.remove("Tags");
    } else {
        request.insert("Tags".to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
    }
    Ok(Value::Object(request))
}

/// The triple WAF addresses one entity by: the NAME it was created under, the SCOPE it lives
/// in and the `Id` that service assigned.
///
/// All three are the parts of this resource's physical id, which IS that triple
/// ([`super::template::wafv2_entity_identity`]), so a call is addressed by the identity WAF
/// really minted and never by a stand-in the naming rules computed. A record whose id is not
/// such a triple — an entity created before its scope was known, or one adopted under the
/// entity id alone — is addressed by the declaration's own name and scope with that id.
///
/// A declaration with no `Scope` carries none, and WAF's own validation of its required
/// member is what refuses the call — this module never stands a value in for one the
/// template did not declare.
pub(crate) fn wafv2_entity_key(resource: &StoredResource) -> Value {
    let identity = resource.physical_resource_id.as_str();
    let parts = super::template::wafv2_entity_identity_parts(identity);
    let mut key = Map::new();
    key.insert(
        "Name".to_string(),
        Value::String(
            parts
                .map(|(name, _, _)| name.to_string())
                .unwrap_or_else(|| declared_name(resource)),
        ),
    );
    if let Some(scope) = parts
        .map(|(_, _, scope)| scope.to_string())
        .or_else(|| property(resource, WAFV2_SCOPE))
    {
        key.insert(WAFV2_SCOPE.to_string(), Value::String(scope));
    }
    key.insert(
        "Id".to_string(),
        Value::String(
            parts
                .map(|(_, id, _)| id.to_string())
                .unwrap_or_else(|| identity.to_string()),
        ),
    );
    Value::Object(key)
}

/// The same document with every member the two sides spell DIFFERENTLY put in `spelling`'s
/// spelling, and everything else — the rules around a statement, the statements it is
/// nested in — carried through as it stands.
///
/// Three members are in that position:
///
/// * a byte-match statement's search value, the one place a WAFv2 rule tree holds a BLOB
///   (`ByteMatchStatement$SearchString`, "a string value that you want WAF to search for"),
///   which travels base64-encoded on the awsJson wire while a template declares the bytes
///   themselves ([`wafv2_search_string_encoded`], [`wafv2_search_string_decoded`]);
/// * the ARN a reference statement names another entity by, which the API declares as `ARN`
///   and the resource types write as `Arn` ([`wafv2_reference_arn`]);
/// * the patterns of a regex pattern set, which the API carries as a list of `Regex`
///   STRUCTURES and the resource type declares as the list of the expressions themselves
///   ([`wafv2_regular_expressions`]).
///
/// Both directions of each difference are this walk's business, so the request a declaration
/// becomes and the configuration the entity reads back as are spelled the way each side
/// spells them — a rule naming an IP set reaches that API under the member it requires
/// rather than being refused for a member the call did not carry.
///
/// `depth` is how many levels are already above this one, so the outermost call passes `0`;
/// a document deeper than [`MAX_PROPERTY_NESTING`] is refused rather than walked.
pub(crate) fn wafv2_spelled(
    value: &Value,
    depth: usize,
    spelling: Wafv2Spelling,
) -> Result<Value, Refusal> {
    if depth >= MAX_PROPERTY_NESTING {
        return Err(too_deeply_nested());
    }
    match value {
        Value::Object(members) => {
            let mut rewritten = Map::new();
            for (key, member) in members {
                let member = match (key.as_str(), member) {
                    (WAFV2_BYTE_MATCH_STATEMENT, Value::Object(statement)) => {
                        // The statement's own members carry no further statement, so a
                        // rewritten one is not descended into.
                        Value::Object(match spelling {
                            Wafv2Spelling::Wire => wafv2_search_string_encoded(statement),
                            Wafv2Spelling::Template => wafv2_search_string_decoded(statement),
                        })
                    }
                    // Each entry of the list is one pattern on either side, so the entries
                    // are put in this side's form and not descended into: what they hold is
                    // the expression itself, which no walk of this one rewrites.
                    (WAFV2_REGULAR_EXPRESSION_LIST, Value::Array(patterns)) => {
                        Value::Array(wafv2_regular_expressions(patterns, spelling))
                    }
                    (name, Value::Object(statement))
                        if WAFV2_REFERENCE_STATEMENTS.contains(&name) =>
                    {
                        // The ARN member is renamed and the statement's REMAINING members
                        // (a forwarded-IP configuration, the overrides of a referenced
                        // group, a field to match) are carried through the same walk, none
                        // of them being a reference statement itself.
                        let renamed = Value::Object(wafv2_reference_arn(statement, spelling));
                        wafv2_spelled(&renamed, depth + 1, spelling)?
                    }
                    _ => wafv2_spelled(member, depth + 1, spelling)?,
                };
                rewritten.insert(key.clone(), member);
            }
            Ok(Value::Object(rewritten))
        }
        Value::Array(items) => {
            let mut rewritten = Vec::with_capacity(items.len());
            for item in items {
                rewritten.push(wafv2_spelled(item, depth + 1, spelling)?);
            }
            Ok(Value::Array(rewritten))
        }
        scalar => Ok(scalar.clone()),
    }
}

/// One reference statement with the ARN it names another entity by under the member
/// `spelling`'s side names it.
///
/// Towards the API the template's spelling is what is renamed, since the member the call
/// requires is [`WAFV2_REFERENCE_ARN`]; a document that already carries that member keeps
/// its value, so a declaration written in the API's own spelling is not rewritten by a
/// template-spelled one beside it.
///
/// Towards a TEMPLATE both spellings are reported, exactly as a byte-match statement's
/// search value is ([`wafv2_search_string_decoded`]): the drift comparison compares only a
/// member the declaration itself carries, so an entity nobody changed is not reported as
/// modified whichever of them its declaration used.
pub(crate) fn wafv2_reference_arn(
    statement: &Map<String, Value>,
    spelling: Wafv2Spelling,
) -> Map<String, Value> {
    let mut rewritten = statement.clone();
    match spelling {
        Wafv2Spelling::Wire => {
            if let Some(declared) = rewritten.remove(WAFV2_TEMPLATE_REFERENCE_ARN) {
                if !rewritten.contains_key(WAFV2_REFERENCE_ARN) {
                    rewritten.insert(WAFV2_REFERENCE_ARN.to_string(), declared);
                }
            }
        }
        Wafv2Spelling::Template => {
            if let Some(reported) = rewritten.get(WAFV2_REFERENCE_ARN).cloned() {
                rewritten.insert(WAFV2_TEMPLATE_REFERENCE_ARN.to_string(), reported);
            }
        }
    }
    rewritten
}

/// The patterns of a regex pattern set in `spelling`'s form.
///
/// The API carries each pattern as a `Regex` STRUCTURE — a shape whose single member
/// `RegexString` is "the string representing the regular expression" — while the resource
/// type declares `RegularExpressionList` as the list of the expressions THEMSELVES. So a
/// declared pattern is wrapped in that structure on the way to the API, where the member it
/// requires is [`WAFV2_REGEX_STRING`], and the structure the entity reads back as is reported
/// to a template as the expression it holds: the drift comparison then compares the
/// expressions a declaration lists against the expressions that service holds, rather than
/// reading the shape the wire carries them in as a changed configuration.
///
/// An entry that is not in the form its side carries is left exactly as written: a
/// declaration already in the API's own spelling reaches that API unchanged, and a pattern
/// WAF reported under no `RegexString` carries whatever it does carry — WAF's own validation
/// of the member a request then does not carry is what judges it, rather than this walk
/// dropping a value a template did declare.
pub(crate) fn wafv2_regular_expressions(
    patterns: &[Value],
    spelling: Wafv2Spelling,
) -> Vec<Value> {
    patterns
        .iter()
        .map(|pattern| match spelling {
            Wafv2Spelling::Wire => match scalar_text(pattern) {
                Some(declared) => {
                    let mut regex = Map::new();
                    regex.insert(WAFV2_REGEX_STRING.to_string(), Value::String(declared));
                    Value::Object(regex)
                }
                None => pattern.clone(),
            },
            Wafv2Spelling::Template => match pattern.get(WAFV2_REGEX_STRING).and_then(scalar_text) {
                Some(reported) => Value::String(reported),
                None => pattern.clone(),
            },
        })
        .collect()
}

/// One byte-match statement as the API takes it: its search value base64-encoded, which is
/// how the awsJson wire carries the blob `SearchString` is.
///
/// A template declares that value in one of two spellings — the bytes as text, or the
/// already-encoded form for bytes that are not text — and both name the same blob, so the
/// encoded spelling goes through as it is and the text one is encoded here. The codec is
/// `aws_smithy_types::base64`, the one the wire serializers of this workspace use.
///
/// A declaration whose encoded spelling is not a scalar is NOT one of the two, and is left
/// exactly as written: WAF's own validation of the member it then does not carry is what
/// judges it, rather than this walk dropping the value a template did declare.
pub(crate) fn wafv2_search_string_encoded(statement: &Map<String, Value>) -> Map<String, Value> {
    let mut rewritten = statement.clone();
    let already_encoded = rewritten
        .get(WAFV2_SEARCH_STRING_BASE64)
        .and_then(scalar_text);
    if let Some(encoded) = already_encoded {
        rewritten.remove(WAFV2_SEARCH_STRING_BASE64);
        rewritten.insert(WAFV2_SEARCH_STRING.to_string(), Value::String(encoded));
        return rewritten;
    }
    if let Some(declared) = rewritten.get(WAFV2_SEARCH_STRING).and_then(scalar_text) {
        rewritten.insert(
            WAFV2_SEARCH_STRING.to_string(),
            Value::String(::aws_smithy_types::base64::encode(declared)),
        );
    }
    rewritten
}

/// One byte-match statement as a TEMPLATE spells it: the search value in BOTH spellings a
/// template can declare it in, so the drift comparison — which compares only a member the
/// declaration itself carries — finds it in the spelling that declaration wrote, and an
/// entity nobody changed is not reported as modified.
///
/// The encoded spelling is always reported, being the one the wire carried. The text
/// spelling is reported beside it where the bytes ARE text; bytes that are not text have no
/// text spelling, which is why a template declaring them has to use the encoded one.
pub(crate) fn wafv2_search_string_decoded(statement: &Map<String, Value>) -> Map<String, Value> {
    let mut rewritten = statement.clone();
    let Some(encoded) = rewritten.get(WAFV2_SEARCH_STRING).and_then(scalar_text) else {
        return rewritten;
    };
    let decoded = ::aws_smithy_types::base64::decode(&encoded)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    rewritten.insert(
        WAFV2_SEARCH_STRING_BASE64.to_string(),
        Value::String(encoded),
    );
    match decoded {
        Some(text) => {
            rewritten.insert(WAFV2_SEARCH_STRING.to_string(), Value::String(text));
        }
        None => {
            rewritten.remove(WAFV2_SEARCH_STRING);
        }
    }
    rewritten
}

/// Call one WAFv2 operation on the awsJson1_1 wire its model declares.
pub(crate) async fn call_wafv2(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc(
        ctx,
        WAFV2_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{WAFV2_TARGET_PREFIX}.{operation}"),
        request,
    )
    .await
}

// ---------------------------------------------------------------------------
// AWS WAF (WAFv2): AWS::WAFv2::WebACLAssociation
// ---------------------------------------------------------------------------

/// The two properties an `AWS::WAFv2::WebACLAssociation` binds, which are also the two
/// members `AssociateWebACL` takes under exactly these names: the protected resource and
/// the web ACL to put in front of it.
pub(crate) const WAFV2_ASSOCIATION_RESOURCE_ARN: &str = "ResourceArn";
pub(crate) const WAFV2_ASSOCIATION_WEB_ACL_ARN: &str = "WebACLArn";

/// The calls that make, remove and read back a binding between a protected resource and a
/// web ACL.
pub(crate) const WAFV2_ASSOCIATE: &str = "AssociateWebACL";
pub(crate) const WAFV2_DISASSOCIATE: &str = "DisassociateWebACL";
pub(crate) const WAFV2_GET_FOR_RESOURCE: &str = "GetWebACLForResource";

/// The member `GetWebACLForResource` answers the web ACL in front of a resource under, and
/// the member of that web ACL carrying the ARN a declaration names it by.
pub(crate) const WAFV2_WEB_ACL_MEMBER: &str = "WebACL";
pub(crate) const WAFV2_ARN: &str = "ARN";

/// Put the web ACL an `AWS::WAFv2::WebACLAssociation` declares in front of the resource it
/// names.
///
/// This type is no entity of AWS WAF's own, so there is nothing to create: its two
/// properties are `AssociateWebACL`'s own two members, and that call is the whole
/// deployment of one. WAF is also what JUDGES the pair — "your request references an ARN
/// that is malformed, or corresponds to a resource with which a web ACL can't be
/// associated" is its `WAFInvalidParameterException`, and a `WebACLArn` naming no web ACL
/// its `WAFNonexistentItemException` — so a declaration naming a resource kind a web ACL
/// can never front is refused by that service and the resource fails, rather than being
/// recorded as a protection nothing could apply.
///
/// What the resource IS, is the pair it bound, so the physical id answered here is that
/// pair ([`super::template::composite_identity`]) read off the document the call was made
/// with: a reference to a web ACL of the same stack carries the ARN AWS WAF minted for it,
/// which no naming rule could have computed.
pub(crate) async fn associate_web_acl(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        WAFV2_ASSOCIATION_RESOURCE_ARN.to_string(),
        Value::String(required_property(
            resource,
            WAFV2_ASSOCIATION_RESOURCE_ARN,
        )?),
    );
    request.insert(
        WAFV2_ASSOCIATION_WEB_ACL_ARN.to_string(),
        Value::String(required_property(resource, WAFV2_ASSOCIATION_WEB_ACL_ARN)?),
    );
    call_wafv2(ctx, region, WAFV2_ASSOCIATE, &Value::Object(request)).await?;
    // The pair is computed again HERE, from the document the call was made with, because
    // this pass is the one that owns the id: the declaration was resolved before AWS WAF
    // had minted the web ACL's ARN, so the pair
    // [`super::template::resolve_properties`] stamped on the record carries the stand-in
    // the naming rules computed, and the pair this resource really bound is the one the
    // re-pointed document names.
    Ok(Created {
        physical_resource_id: super::template::composite_identity(
            &resource.resource_type,
            &resource.properties,
        ),
        attributes: BTreeMap::new(),
    })
}

/// Take the binding a stack made away again.
///
/// `DisassociateWebACL` addresses a binding by the PROTECTED resource alone — a resource
/// carries at most one web ACL in front of it — and what this resource IS, is the PAIR it
/// bound: so the binding is read back first and taken away only while the web ACL in front
/// of the resource is still the one this record bound. A resource carrying another web ACL,
/// or none at all, no longer carries the pair this record names — it is already in the state
/// the delete asks for, and disassociating it would take away a binding this record never
/// made, which is exactly what a replacement's cleanup must not do.
pub(crate) async fn disassociate_web_acl(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let resource_arn = required_property(resource, WAFV2_ASSOCIATION_RESOURCE_ARN)?;
    let web_acl_arn = required_property(resource, WAFV2_ASSOCIATION_WEB_ACL_ARN)?;
    if web_acl_in_front_of(ctx, region, &resource_arn).await? != Some(web_acl_arn) {
        return Ok(());
    }
    let mut request = Map::new();
    request.insert(
        WAFV2_ASSOCIATION_RESOURCE_ARN.to_string(),
        Value::String(resource_arn),
    );
    match call_wafv2(ctx, region, WAFV2_DISASSOCIATE, &Value::Object(request)).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == WAFV2_NONEXISTENT_ITEM => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The binding as AWS WAF reports it, for drift detection: the protected resource the
/// declaration names, and the ARN of the web ACL that service has in front of it NOW — so a
/// binding re-pointed outside the stack is reported as modified and one taken away as
/// deleted.
pub(crate) async fn describe_web_acl_association(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let resource_arn = required_property(resource, WAFV2_ASSOCIATION_RESOURCE_ARN)?;
    let Some(web_acl_arn) = web_acl_in_front_of(ctx, region, &resource_arn).await? else {
        return Ok(None);
    };
    let mut reported = Map::new();
    reported.insert(
        WAFV2_ASSOCIATION_RESOURCE_ARN.to_string(),
        Value::String(resource_arn),
    );
    reported.insert(
        WAFV2_ASSOCIATION_WEB_ACL_ARN.to_string(),
        Value::String(web_acl_arn),
    );
    Ok(Some(Value::Object(reported)))
}

/// The ARN of the web ACL AWS WAF has in front of `resource_arn` now, or `None` for a
/// resource nothing is in front of.
///
/// `GetWebACLForResource` is the one read of a binding, and a resource with none is not an
/// error: "the web ACL that is associated with the resource. If there is no associated
/// resource, WAF returns a null web ACL" (`GetWebACLForResourceResponse$WebACL`). A resource
/// that service no longer holds at all answers its own not-found code, which is the same
/// absence.
pub(crate) async fn web_acl_in_front_of(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_arn: &str,
) -> Result<Option<String>, Refusal> {
    let mut request = Map::new();
    request.insert(
        WAFV2_ASSOCIATION_RESOURCE_ARN.to_string(),
        Value::String(resource_arn.to_string()),
    );
    let answered =
        match call_wafv2(ctx, region, WAFV2_GET_FOR_RESOURCE, &Value::Object(request)).await {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == WAFV2_NONEXISTENT_ITEM => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
    Ok(answered
        .get(WAFV2_WEB_ACL_MEMBER)
        .and_then(|web_acl| web_acl.get(WAFV2_ARN))
        .and_then(scalar_text))
}
