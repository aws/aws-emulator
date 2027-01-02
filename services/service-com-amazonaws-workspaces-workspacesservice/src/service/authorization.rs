// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for — the
//! authorization step taken ahead of every operation, before any handler reads or writes
//! anything.
//!
//! AWS decides authorization at the IAM layer, ahead of the service looking at what a handler
//! would do, so a caller whose identity-based policies do not grant the action — or that an
//! explicit `Deny` covers — is told it is not authorized and the call changes nothing. It is a
//! fact of the CREDENTIAL the request presented and of the policies in force on the principal it
//! speaks for, not of this service's store, so it is decided once here rather than in each of
//! this service's handlers.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session STS minted
//!    that key for (`sts_store::resolve_caller`, the same record `sts:GetCallerIdentity` answers
//!    from, so the principal a refusal blames is the one the caller reads back for the
//!    credentials it signed with), else the IAM user that owns the long-term key, else the
//!    account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM service's OWN
//!    accessors (`principal_policies`, `permissions_boundary_document`), where the collection
//!    rule itself lives — so a document `iam:PutRolePolicy` wrote takes effect on the next
//!    request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE evaluation of
//!    those documents against `(action, resource, condition context)`, so this service and every
//!    other one handed the same documents answer alike: an explicit `Deny` wins, otherwise an
//!    `Allow` about the request grants it, and with neither the request falls to IAM's default
//!    deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the sentence a refusal carries
//! does.
//!
//! ## What the decision is made about
//!
//! The ACTION is `workspaces:<OperationName>` — this service's `arnNamespace`, which is also its
//! `sigv4Name` (`smithy_query(query="service_info")`) — in front of the operation the request
//! named, so one statement scoped to this service's actions covers every operation of it and
//! nothing outside it.
//!
//! The RESOURCE is what the REQUEST addresses, and a statement's `Resource` element is matched
//! against an ARN: a request that names one of this service's resources is judged against that
//! resource's ARN, so a grant scoped to one group's, directory's, WorkSpace's, image's, bundle's,
//! alias's or pool's ARN covers the calls on that resource and no sibling's. The identifiers a
//! request names them by are read at the members the model binds an identifier to
//! ([`IDENTIFIER_MEMBERS`]) — only those, because a request may carry members the input shape
//! does not declare, which the codec discards and no operation acts on — and the resource TYPE
//! each identifier names is fixed by the identifier's own form ([`RESOURCE_TYPES`]), which is
//! what lets the kind-agnostic `ResourceId` of a tag call be placed in its class exactly as the
//! store places it (`crate::state::message_tag_resource_not_found`). A request naming SEVERAL
//! resources needs the grant for each: every resource an action acts on is part of what it asks
//! for.
//!
//! Two kinds of request address no ARN, and they are not the same question:
//!
//! * an action that authorizes against NO resource ([`RESOURCE_LESS_ACTIONS`]) is granted only
//!   by a statement whose `Resource` element covers `*`, because there is no ARN for an element
//!   scoped to one to match — and its refusal states no `on resource:` clause, there being
//!   nothing to name in it;
//! * a request of any OTHER action that names no identifier this gate reads leaves the resource
//!   UNKNOWN — a create names a resource that does not exist yet, whose ARN is no value a policy
//!   could have been written against — so it keeps the weaker GRANT question: whether any
//!   readable `Allow` covers the action at all. Refusing it on the resource element instead
//!   would deny the calls AWS permits. A `Deny` is always decided against the resource, so a
//!   `Deny` scoped to the ARN a request addresses still refuses it.
//!
//! The CONDITION CONTEXT is what the request carries that the global tag keys are built from:
//! `aws:RequestTag/<key>` for the tags the request attaches, `aws:TagKeys` for every tag key it
//! names, and `aws:ResourceTag/<key>` for the tags the addressed resource HOLDS. That is what
//! lets a grant scoped by a tag be decided here exactly as IAM decides it. A key outside
//! [`PUBLISHED_CONDITION_KEYS`] leaves its statement undecided, which never grants and never
//! weakens a deny.
//!
//! ## How the request is read
//!
//! Through the PROTOCOL the request arrived in and the operation's own input schema
//! ([`read_document`]), never by parsing the body as one wire format: this service answers the
//! same operations over `awsJson1_1` and over `rpcv2Cbor` (`smithy_query(query="service_info")`),
//! so a gate that read one of them would judge every request of the other against no resource and
//! no tag. What the walk then reads is the operation's own input rendered under its modelled
//! member names — this model renames no member on the wire, declaring no `jsonName` — so one
//! reading serves both protocols, and a member the input shape does not declare is already gone,
//! the codec having dropped it.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither STS nor
//!   IAM holds a record for resolves to the account's own identity, which is not a principal the
//!   IAM store holds policies for — the position AWS account root credentials are in. Such a
//!   request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed policy
//!   belongs to AWS rather than to this account, so the IAM store holds no document for it;
//!   refusing on a grant this emulator cannot see would deny access AWS permits. An explicit
//!   `Deny` in a document that CAN be read still refuses, and a permissions boundary the store
//!   DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no role can exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no principal
//! spelling, so every action it asks for is refused, and the refusal names the credential's
//! STATE rather than the key id it presented, which this module never quotes back. (In the
//! assembled emulator the layer that authenticates a request refuses an expired credential
//! before any handler runs.)
//!
//! Resolving the caller goes through STS's own `resolve_caller`, which first materialises the
//! session expiries the clock has already made due; that write is owed at the same instant
//! whether or not anybody called, which is why a REPORTING operation of this service takes this
//! decision too.
//!
//! A call this gate REFUSES reaches no handler, which is why — exactly as for every other
//! request this service refuses before dispatch — nothing is recorded for it in event history
//! (see [`super::management_events`]).

use std::sync::Arc;
use std::time::SystemTime;

use ::serde_json::Value;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};
use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, DeserializableStruct, ErasedOperation, Operation, OperationContext,
    ServerHttpProtocol, Service,
};

use crate::ops::types::shared_types::{AccessDeniedException, SCHEMA_ACCESS_DENIED_EXCEPTION};

/// The namespace this service's actions are published under, which is also its signing name and
/// its `arnNamespace` (`smithy_query(query="service_info")`): a policy statement spells an action
/// of it `workspaces:<OperationName>`, and every ARN of this service carries it as the service
/// part.
pub const ACTION_PREFIX: &str = "workspaces";

/// How IAM writes the resource of a request that addresses no single resource: every resource
/// the statement's own `Resource` element covers.
pub const EVERY_RESOURCE: &str = "*";

/// The wire error code an unauthorized caller is refused with: the authorization layer's own
/// answer, which this model also declares as a shape
/// (`com.amazonaws.workspaces#AccessDeniedException`, "The user is not authorized to access a
/// resource").
pub const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The HTTP status an authorization failure carries: IAM refuses an unauthorized request as
/// FORBIDDEN, which is the status a recorded refusal of one of this service's actions carries —
/// not the 400 this model defaults its own error shapes to, the refusal being the authorization
/// layer's answer rather than one of the operation's modelled outcomes.
pub const ACCESS_DENIED_STATUS: u16 = 403;

/// What a refusal names as the principal of a request whose session credential has already
/// expired: that credential speaks for nobody, and the key it presented is not quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The condition keys this gate can answer for, whether or not the request carries a value for
/// each: the three global tag families, which are the keys a WorkSpaces grant is scoped by. A key
/// outside this set leaves its statement undecided, which never grants and never weakens a deny.
const PUBLISHED_CONDITION_KEYS: &[&str] = &["aws:RequestTag/", "aws:ResourceTag/", "aws:TagKeys"];

/// The ARN resource TYPE each identifier form names, longest form first so an identifier is
/// placed in the narrowest class whose prefix it carries.
///
/// The forms are the ones the model's own identifier shapes fix — from
/// `smithy_query(query="shape",
/// shape="IpGroupId,WorkspaceId,ConnectionAliasId,DirectoryId,BundleId,WorkspaceImageId,WorkspacesPoolId")`:
/// `^wsipg-`, `^ws-`, `^wsca-`, `^((d-)|(wsd-))`, `^wsb-`, `^wsi-` and `^wspool-` — so the text
/// up to and including the first `-` is what places an identifier in a class, exactly as the
/// store places the kind-agnostic `ResourceId` of a tag call
/// (`crate::state::message_tag_resource_not_found`). The resource type each class carries is the
/// one a WorkSpaces ARN names that kind by.
const RESOURCE_TYPES: &[(&str, &str)] = &[
    ("wspool-", "workspacespool"),
    ("wsipg-", "workspaceipgroup"),
    ("wsca-", "connectionalias"),
    ("wsb-", "workspacebundle"),
    ("wsi-", "workspaceimage"),
    ("wsd-", "directory"),
    ("ws-", "workspace"),
    ("d-", "directory"),
];

/// The members a request names one of this service's resources at, read for the identifier they
/// carry.
///
/// Every member of this model whose target is one of the identifier shapes above, or a list of
/// them, is here — held to the model by
/// `every_modelled_identifier_member_is_read_for_its_resource` below, so a member that starts
/// naming a resource later is read rather than silently ignored — together with the kind-agnostic
/// members the tagging and the per-resource property calls name a resource by (`ResourceId`,
/// `ResourceIds`), whose target is the model's unconstrained `NonEmptyString` and which carry an
/// identifier of whichever class the identifier's own form names.
///
/// Only a member the model BINDS is read: a request may carry members the input shape does not
/// declare, which the codec discards, so reading an identifier out of one would judge the request
/// against a resource the operation never acts on. The members are read wherever they sit — at
/// the top of a request or inside the structures its body nests — because a batch call names the
/// resources it acts on one structure down.
const IDENTIFIER_MEMBERS: &[&str] = &[
    "AliasId",
    "AliasIds",
    "BundleId",
    "BundleIds",
    "DirectoryId",
    "DirectoryIds",
    "GroupId",
    "GroupIds",
    "ImageId",
    "ImageIds",
    "PoolId",
    "PoolIds",
    "PrimaryWorkspaceId",
    "ResourceId",
    "ResourceIds",
    "SourceImageId",
    "SourceWorkspaceId",
    "WorkspaceId",
    "WorkspaceIds",
];

/// The operations that authorize against NO resource: the account-level actions, whose subject is
/// the account's own configuration rather than any WorkSpaces resource.
///
/// Each one's input names no resource of this service at all — from
/// `smithy_query(query="operation",
/// operation="DescribeAccount,DescribeAccountModifications,ModifyAccount,ListAvailableManagementCidrRanges")`,
/// whose inputs carry the account's BYOL settings, the page of modifications made to them and a
/// CIDR range constraint — which is why the service-authorization reference lists them with no
/// resource type: there is no ARN for a statement's `Resource` element to be scoped to, so only a
/// statement covering every resource grants them.
const RESOURCE_LESS_ACTIONS: &[&str] = &[
    "DescribeAccount",
    "DescribeAccountModifications",
    "ListAvailableManagementCidrRanges",
    "ModifyAccount",
];

/// The most resources one request is judged against, and the deepest the walk that finds them
/// descends into its body.
///
/// The decision costs one policy evaluation per distinct resource and one store read, both of
/// which a request could otherwise grow by naming identifiers without end — the gate runs BEFORE
/// the modelled constraints are checked, so the list bounds the model declares have not been
/// applied yet. Both caps sit above this model's own: no input of it admits more than 25
/// identifiers (`smithy_query(query="shape",
/// shape="ConnectionAliasIdList,WorkspaceIdList,IpGroupIdList")`) and none nests one more than a
/// structure inside a list deep, so a body they truncate is one the validation behind this gate
/// refuses whatever the decision was.
const MAX_ADDRESSED_RESOURCES: usize = 64;
const MAX_IDENTIFIER_DEPTH: usize = 8;

/// The most tag keys of one request the condition context carries, for the same reason and with
/// the same standing: the evaluation costs a comparison per key, and the gate runs before the
/// handler's own bound on a tag set (five times [`crate::state::MAX_TAGS_PER_RESOURCE`], the most
/// tags a WorkSpaces resource can hold at all).
const MAX_REQUEST_TAG_KEYS: usize = 5 * crate::state::MAX_TAGS_PER_RESOURCE;

/// An authorization refusal: the sentence IAM states it with, and nothing else — the status and
/// the error shape are this module's constants.
#[derive(Debug, Clone)]
pub struct Denied {
    /// What the caller is told: who was refused, which action, on which resource when the request
    /// addressed one, and which of IAM's rules withheld the grant.
    message: String,
}

impl Denied {
    /// The refusal in IAM's own wording.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// The IAM action `operation` is performed under: `workspaces:<OperationName>`.
#[must_use]
pub fn action_for(operation: &str) -> String {
    iam::iam_action(ACTION_PREFIX, operation)
}

/// Reads one request into the document the decision is made from ([`read_document`]).
///
/// A function POINTER rather than a type parameter on [`Authorized`]: the operation's own type is
/// needed to read its input, and nothing else about the gate is, so one row carries the reader for
/// its operation and the wrapper itself is compiled once per engine type instead of once per
/// operation.
pub type RequestDocument = fn(&dyn ServerHttpProtocol, &RtRequest) -> Value;

/// `req` as the document the decision is made from: the operation's own input, read through
/// `protocol` — the protocol the request ARRIVED in — against that operation's input schema, and
/// rendered under the modelled member names its `awsJson1_1` wire carries (see the module docs).
///
/// `Value::Null` for a request whose input could not be read at all: a body outside the
/// protocol's grammar, or one omitting a member the model requires. Both are refusals the model's
/// own rules state on their own behind this gate, and a document that carries no member names no
/// resource and no tag — which is how such a request is decided here.
///
/// The read is the framework's own (`deserialize_input` + the operation's generated input type),
/// so the members this judges cannot differ from the ones the handler is given; the walk that
/// renders it is the shared one, bounded in depth and in value count where it lives
/// (`service_common::management_events::recorded_shape_in`).
pub fn read_document<O: Operation>(protocol: &dyn ServerHttpProtocol, req: &RtRequest) -> Value {
    let Ok(mut deserializer) = protocol.deserialize_input(req, O::INPUT_SCHEMA) else {
        return Value::Null;
    };
    let read = <O::Input as DeserializableStruct>::deserialize(&mut *deserializer);
    // The deserializer borrows the request and the input it built does not: dropped here so the
    // rendering below holds the input alone.
    drop(deserializer);
    let Ok(input) = read else {
        return Value::Null;
    };
    ::service_common::management_events::recorded_shape_in(
        &input,
        O::INPUT_SCHEMA,
        // Nothing is withheld: this document is read by the decision and never rendered to a
        // caller or written anywhere, and a member whose value was replaced by a redaction
        // literal would be judged as naming that literal.
        ::service_common::management_events::WithheldFromRecord::default(),
        // The member names this model's JSON wire carries, which are the modelled ones: it
        // declares no `jsonName`, and those are the names the gate's member list holds.
        ::service_common::management_events::RecordedDocumentForm::JsonMembers,
    )
}

/// Whether IAM lets this request perform the action of `operation` — the operation's own name,
/// which is the routing key the request named.
///
/// `request` is the request's own document, read for the identifiers and the tags the decision is
/// made from; a body that is no object carries none of them, which is decided as a request that
/// names no resource and no tag.
///
/// `Ok(())` for a request IAM permits and for every caller this gate does not bound (see the
/// module docs); `Err` carries the refusal this service answers as `AccessDeniedException`.
///
/// Taken BEFORE the operation runs and with no store guard of this service held across the
/// decision, so a refused request reads and writes nothing and tells an unauthorized caller
/// nothing about what the account holds.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    request: &Value,
) -> Result<(), Denied> {
    let action = action_for(operation);
    let caller = caller(engine, ctx);
    let requested = request_tag_context(request);
    match addressed(engine, ctx, operation, request) {
        // An action that authorizes against no resource: only a statement covering every
        // resource grants it, and the refusal names none.
        Addressed::NoResource => decide(&caller, &action, EVERY_RESOURCE, &requested, None, false),
        // The resources the request names, each of which the grant has to cover.
        Addressed::Resources(resources) => resources.iter().try_for_each(|resource| {
            let mut context = requested.clone();
            context.extend(resource.resource_tag_context());
            decide(
                &caller,
                &action,
                &resource.arn,
                &context,
                Some(&resource.arn),
                false,
            )
        }),
        // A request whose resource this gate cannot name keeps the weaker grant question.
        Addressed::Unknown => decide(&caller, &action, EVERY_RESOURCE, &requested, None, true),
    }
}

/// IAM's decision about `action` on `resource` for `caller`, under IAM's own evaluation order:
/// `Ok(())` where it is permitted, the refusal otherwise.
///
/// `stated` is the resource a refusal NAMES — `None` for a request with no resource clause to
/// state. `any_resource_suffices` asks the weaker GRANT question instead of the resource one (see
/// the module docs): whether any readable statement allows the action at all.
fn decide(
    caller: &Caller,
    action: &str,
    resource: &str,
    context: &[(String, String)],
    stated: Option<&str>,
    any_resource_suffices: bool,
) -> Result<(), Denied> {
    // The principal spellings travel with the request because that is what a statement's
    // `Principal` element would be matched against; an identity-based document states no such
    // element, so the decision below rests on the action, the resource and the context.
    let request = iam::Request::new(action, resource, &caller.principals)
        .with_context(context)
        .with_published_keys(PUBLISHED_CONDITION_KEYS);
    let documents = iam::prepare_documents(&caller.documents);
    let said = iam::identity_decision_prepared(&documents, &request);
    // The decision is taken FIRST, so an explicit `Deny` in a document that CAN be read refuses
    // the request whatever else the principal carries — including a grant this emulator cannot
    // read, which only lifts the DEFAULT deny of a request no readable statement allows (see the
    // module docs).
    if said == Decision::Denied {
        return Err(refused(
            caller,
            action,
            stated,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        ));
    }
    let granted = iam::is_allowed(said, Decision::NotStated)
        || caller.identity_is_unbounded()
        || (any_resource_suffices && iam::identity_may_allow_action(&documents, action));
    if !granted {
        return Err(refused(
            caller,
            action,
            stated,
            &iam::no_identity_policy_allows(action),
        ));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy can
    // grant" (IAM, permissions boundaries): a grant the boundary does not also allow is not a
    // permission the principal has. The account's own credential carries none.
    if let Some(boundary) = &caller.boundary {
        let boundary = iam::prepare_documents(::std::slice::from_ref(boundary));
        let reason = match iam::identity_decision_prepared(&boundary, &request) {
            Decision::Allowed => return Ok(()),
            // An explicit deny is a fact about the boundary document, so the refusal names it; a
            // boundary that merely states nothing withheld the grant the identity-based policies
            // gave.
            Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
            Decision::NotStated => {
                if any_resource_suffices && iam::identity_may_allow_action(&boundary, action) {
                    return Ok(());
                }
                iam::no_permissions_boundary_allows(action)
            }
        };
        return Err(refused(caller, action, stated, &reason));
    }
    Ok(())
}

/// The refusal IAM states an authorization failure with: who was refused, which action, on which
/// resource where the request addressed one, and which of IAM's rules withheld the grant.
///
/// Every value in it comes from the request and from the stored policies — the principal from the
/// credential the request presented, the action from the operation it named, the resource from
/// the identifier it carried. Both sentences are the shared crate's
/// ([`iam::not_authorized_by_identity_policy`], [`iam::not_authorized_to_perform_action`]), so
/// this service and every other one that reaches the same decision word it alike; a request that
/// addresses no resource states no resource clause, there being nothing to name in it.
fn refused(caller: &Caller, action: &str, resource: Option<&str>, reason: &str) -> Denied {
    let message = match resource {
        Some(resource) => {
            iam::not_authorized_by_identity_policy(&caller.arn, action, resource, reason)
        }
        None => format!(
            "{} {reason}",
            iam::not_authorized_to_perform_action(&caller.arn, action)
        ),
    };
    Denied { message }
}

/// One resource a request names: the ARN the decision is taken against, and the tags it holds.
#[derive(Debug, Clone)]
struct AddressedResource {
    /// The ARN of this service the identifier names, which is what a statement's `Resource`
    /// element is matched against and what a refusal names.
    arn: String,
    /// The tags this resource HOLDS, which are the values of `aws:ResourceTag/<key>`.
    tags: Vec<(String, String)>,
}

impl AddressedResource {
    /// This resource's tags as condition-key values.
    fn resource_tag_context(&self) -> Vec<(String, String)> {
        self.tags
            .iter()
            .map(|(key, value)| (format!("aws:ResourceTag/{key}"), value.clone()))
            .collect()
    }
}

/// What a request addresses, as the decision needs it (see the module docs).
#[derive(Debug, Clone)]
enum Addressed {
    /// The action authorizes against no resource.
    NoResource,
    /// The resources the request names, every one of which the grant has to cover.
    Resources(Vec<AddressedResource>),
    /// The request names no resource this gate can place.
    Unknown,
}

/// The resources this request addresses: the ARN of each WorkSpaces resource its body names at a
/// member the model binds an identifier to, with the tags this service holds that resource under.
///
/// A READ of this service's own store, taken and released before the operation runs: it changes
/// nothing a later caller sees. A resource this service holds no record for still names its ARN —
/// IAM decides a grant from the ARN the request addresses and not from the store — and simply
/// carries no resource tags.
fn addressed<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    operation: &str,
    request: &Value,
) -> Addressed {
    if RESOURCE_LESS_ACTIONS.contains(&operation) {
        return Addressed::NoResource;
    }
    let region = request_region(ctx);
    let mut identifiers: Vec<String> = Vec::new();
    collect_identifiers(request, 0, &mut identifiers);
    let mut resources: Vec<AddressedResource> = Vec::new();
    for identifier in identifiers {
        let Some(resource_type) = resource_type_of(&identifier) else {
            continue;
        };
        let arn = ::emulator_server::emulator_arn(
            ACTION_PREFIX,
            &region,
            &format!("{resource_type}/{identifier}"),
        );
        if resources.iter().any(|held| held.arn == arn) {
            continue;
        }
        resources.push(AddressedResource {
            arn,
            tags: resource_tags_of(engine, &identifier),
        });
        if resources.len() == MAX_ADDRESSED_RESOURCES {
            break;
        }
    }
    if resources.is_empty() {
        return Addressed::Unknown;
    }
    Addressed::Resources(resources)
}

/// The tags this service holds the resource `identifier` names under, as `(key, value)` pairs —
/// empty for an identifier naming no stored resource, and read through the store's OWN lookup, so
/// the tags a decision is taken against are the ones `DescribeTags` reports.
fn resource_tags_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identifier: &str,
) -> Vec<(String, String)> {
    let Some(state) = crate::state::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    store.resource_tags(identifier).map_or_else(Vec::new, |tags| {
        tags.iter()
            .map(|tag| (tag.key.clone(), tag.value.clone().unwrap_or_default()))
            .collect()
    })
}

/// The ARN resource type the identifier `identifier` names, or `None` for a value whose form
/// places it in no class of this service ([`RESOURCE_TYPES`]).
fn resource_type_of(identifier: &str) -> Option<&'static str> {
    RESOURCE_TYPES
        .iter()
        .find(|(prefix, _)| identifier.starts_with(prefix))
        .map(|(_, resource_type)| *resource_type)
}

/// Every identifier the request document `request` names at one of [`IDENTIFIER_MEMBERS`],
/// wherever it sits — at the top of the body or inside the structures and lists it nests, which
/// is where a batch call names the resources it acts on.
///
/// `depth` is how far into the body this call already is: the walk stops at
/// [`MAX_IDENTIFIER_DEPTH`], so a body nested deeper than any modelled input can be costs no more
/// than one that is not, and the walk cannot recurse on a depth the caller chose.
fn collect_identifiers(request: &Value, depth: usize, found: &mut Vec<String>) {
    if depth >= MAX_IDENTIFIER_DEPTH || found.len() >= MAX_ADDRESSED_RESOURCES {
        return;
    }
    match request {
        Value::Object(members) => {
            for (member, value) in members {
                if IDENTIFIER_MEMBERS.contains(&member.as_str()) {
                    match value {
                        Value::String(identifier) => found.push(identifier.clone()),
                        Value::Array(identifiers) => found.extend(
                            identifiers
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_string),
                        ),
                        _ => {}
                    }
                }
                collect_identifiers(value, depth + 1, found);
            }
        }
        Value::Array(elements) => {
            for element in elements {
                collect_identifiers(element, depth + 1, found);
            }
        }
        _ => {}
    }
}

/// The condition-key values the REQUEST itself carries: `aws:RequestTag/<key>` for each tag it
/// attaches and `aws:TagKeys` for every tag key it names — the keys of the tags it attaches, and
/// the keys an untagging request removes.
///
/// `Tags` is a LIST of `{Key, Value}` entries on every tag-carrying operation of this service
/// (`smithy_query(query="shape", shape="TagList,Tag")`), and `TagKeys` the list of keys
/// `DeleteTags` names the tags it removes by, so a body stating either in any other shape carries
/// no tag this gate can read.
fn request_tag_context(request: &Value) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = Vec::new();
    let empty: Vec<Value> = Vec::new();
    for tag in request
        .get("Tags")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .iter()
        .take(MAX_REQUEST_TAG_KEYS)
    {
        let Some(key) = tag.get("Key").and_then(Value::as_str) else {
            continue;
        };
        let value = tag.get("Value").and_then(Value::as_str).unwrap_or_default();
        context.push((format!("aws:RequestTag/{key}"), value.to_string()));
        // `aws:TagKeys` carries one value per key the request names, which is what IAM's set
        // qualifiers compare against.
        context.push(("aws:TagKeys".to_string(), key.to_string()));
    }
    for key in request
        .get("TagKeys")
        .and_then(Value::as_array)
        .unwrap_or(&empty)
        .iter()
        .take(MAX_REQUEST_TAG_KEYS)
        .filter_map(Value::as_str)
    {
        context.push(("aws:TagKeys".to_string(), key.to_string()));
    }
    context
}

/// The Region this request was signed for, which is the Region of every ARN it addresses: a
/// directory, a WorkSpace and an IP access control group each live in one Region, so a request
/// addresses the resources of the Region its credential scope names. The SAME reading the audit
/// leg takes ([`super::management_events`]).
fn request_region(ctx: &OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers).map_or_else(
        || super::management_events::DEFAULT_REGION.to_string(),
        |scope| scope.region,
    )
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal: the session ARN STS reports, and the ARN of the IAM role
    /// behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose document
    /// this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which holds no IAM
    /// policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does not hold —
    /// an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no readable
    /// document DENIES the action: the account's own credential, which holds no IAM policies, or
    /// a principal carrying a grant this emulator cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's OWN
    /// accessors: the documents in force on it, whether it carries an attachment whose document
    /// this emulator cannot read, and the permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's own
            // catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in force on it.
fn caller<Eng: Send + Sync + 'static>(engine: &Eng, ctx: &OperationContext<'_>) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is the account's
        // own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let identity = match identity {
        Ok(identity) => identity,
        // The session credential has expired, so it speaks for nobody: no documents, no principal
        // spelling, and every action it asks for falls to the default deny.
        Err(_expired) => {
            return Caller {
                arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
                ..Caller::default()
            };
        }
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        arn: identity.arn,
        ..Caller::default()
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it never minted
    // is the account's ambient identity — but IAM's store maps an access key id to the user that
    // owns it (`access_keys`, the map IAM's own `GetUser` resolves a caller through), so a request
    // signed with one speaks for THAT user and is judged on the user's policies rather than served
    // as the account. A key the IAM store does not hold either really is the account's own
    // published credential.
    if caller.account_credential {
        if let Some(user_arn) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
            .map(|user| user.arn.clone())
        {
            caller.account_credential = false;
            caller.arn = user_arn.clone();
            caller.principals = vec![user_arn];
        }
    }
    if let Some(role_name) = ::service_common::iam_role::assumed_role_session_role_name(&caller.arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed by the
        // ARN the account holds it under — which carries its PATH, where the session ARN does not.
        if let Some(role_arn) = store
            .roles
            .get(&iam_store::name_key(role_name))
            .map(|held| held.arn.clone())
        {
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

/// One row of this service's routing table served behind the IAM decision: only a call IAM permits
/// reaches what this wrapper serves.
///
/// It holds no operation of its own beyond the dispatch it wraps: the one it serves a permitted
/// request through is the row the audited table built, so the framework still owns the whole
/// deserialize -> validate -> handle -> serialize sequence and every status, code and message it
/// answers with.
pub struct Authorized<Eng> {
    /// The operation shape name, which is both this row's routing key and the name of the IAM
    /// action the request is judged under.
    name: &'static str,
    /// Reads the request into the document the decision is made from, through the protocol it
    /// arrived in and THIS operation's input schema ([`read_document`]).
    document: RequestDocument,
    /// The shared engine, so the principal's policies are read from the one store every service
    /// of this emulator shares.
    engine: Arc<Eng>,
    /// Serves the request the decision admitted.
    served: Box<dyn ErasedOperation>,
}

impl<Eng> Authorized<Eng> {
    /// Put `served`, already constructed from the shared engine, behind the IAM decision, reading
    /// each request through `document`.
    pub fn new(
        name: &'static str,
        document: RequestDocument,
        engine: Arc<Eng>,
        served: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            name,
            document,
            engine,
            served,
        }
    }
}

/// The refusal as this endpoint puts it on the wire: this service's own modelled
/// `AccessDeniedException` at [`ACCESS_DENIED_STATUS`], rendered through the protocol the request
/// arrived in, so it is the envelope every other error of that request is rendered in — this
/// service answers the same operations as `awsJson1_1` and as `rpcv2Cbor`.
fn denied_response(protocol: &dyn ServerHttpProtocol, denied: &Denied) -> RtResponse {
    let refused = AccessDeniedException {
        message: Some(denied.message.clone()),
    };
    match protocol.serialize_error(
        &refused,
        &SCHEMA_ACCESS_DENIED_EXCEPTION,
        ACCESS_DENIED_CODE,
        ACCESS_DENIED_STATUS,
    ) {
        Ok(response) => response,
        // The envelope is built from this crate's own schema and a message of its own, so it
        // cannot fail to render; a failure is still answered rather than leaving the caller
        // waiting, and it is answered as a REFUSAL, never as a success.
        Err(failed) => {
            ::tracing::warn!(
                error = %failed,
                "the authorization refusal could not be rendered in this service's envelope"
            );
            RtResponse::new(
                ::aws_smithy_runtime_api::http::StatusCode::try_from(ACCESS_DENIED_STATUS)
                    .expect("the status is a constant of this module"),
                ::aws_smithy_types::body::SdkBody::from(
                    format!("{{\"__type\":\"{ACCESS_DENIED_CODE}\"}}").as_bytes(),
                ),
            )
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for Authorized<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The decision and the answer to a refused request are taken in ONE statement: the
            // protocol is read out of `&dyn ErasedServiceDefinition`, which is not `Sync`, so
            // holding it across the await below would make this future non-`Send`.
            let refused = {
                let wire = svc.definition().wire_protocol(req);
                // WHICH operation this is: the name this row serves, which is the routing key the
                // protocol resolved for it, so the action asked about cannot drift from the
                // operation served — and the document is THAT operation's input, read through the
                // protocol the request arrived in.
                let document = (self.document)(wire.protocol(), req);
                match authorize(&*self.engine, ctx, self.name, &document) {
                    Ok(()) => None,
                    Err(denied) => {
                        ::tracing::info!(
                            operation = %self.name,
                            "iam does not allow this caller to perform this action"
                        );
                        Some(denied_response(wire.protocol(), &denied))
                    }
                }
            };
            match refused {
                Some(response) => response,
                None => self.served.run(svc, req, ctx).await,
            }
        })
    }

    /// The wrapped dispatch's own answer: wrapping an operation must not change which schemes sign
    /// it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.served.auth_schemes()
    }
}

#[cfg(test)]
mod tests;
