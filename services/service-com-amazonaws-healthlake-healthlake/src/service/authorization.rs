// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a request to this service perform the action it asks for on the
//! resource it names — the decision an operation takes BEFORE it reads or writes
//! anything of this service's store.
//!
//! Every operation of this service is an IAM-authorized action, and AWS takes that
//! decision at the IAM layer, ahead of the service looking at what the request named:
//! a caller whose permissions do not cover the action is told it is not authorized
//! rather than told anything about the resource, and nothing the call would have
//! written is written. The answer is the modelled `AccessDeniedException` (HTTP 403),
//! which every operation deciding it declares.
//!
//! The pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for, read from the
//!    SAME place `sts:GetCallerIdentity` answers from, so the principal a refusal
//!    blames is the one the caller reads back for the credentials it signed with
//!    ([`request_caller`]);
//! 2. **what it may do** — the identity-based documents the IAM store holds for that
//!    principal, through IAM's own `principal_policies` accessor (so a document
//!    `iam:PutUserPolicy` wrote is in force on the next request and deleting it lifts
//!    it again), the permissions boundary that caps them, and the session policies the
//!    mint of a temporary credential scoped it with;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE
//!    evaluation of policy documents against `(action, resource, principal)`, so this
//!    service and every other one handed the same documents answer alike.
//!
//! Only the store LOOKUPS live here; neither the decision nor the reading of a
//! principal ARN does. That is the split every other gate in this tree makes, and the
//! lookups stay in this crate for the reason those keep theirs there: hoisting them
//! into `service-common` would make every service depending on that crate link the IAM
//! and STS service crates.
//!
//! ## The action and the resource
//!
//! The action is `<signing name>:<OperationName>` — this service's `arnNamespace`,
//! which is also the name every request to it is signed under, read off the request's
//! own resolved identity rather than restated here — so one statement scoped to this
//! service's actions covers every operation of it and nothing outside it.
//!
//! The resource is the one the REQUEST addresses, in the form the model's own ARN
//! template mints it ([`crate::state::profile_arn`] for a data transformation profile,
//! [`crate::state::datastore_arn`] for a FHIR data store). Taking the id from the
//! request rather than from a stored record is also what keeps a refused call from
//! telling an unauthorized caller whether the resource it named exists.
//!
//! This service publishes no resource-based policy of its own — its model declares no
//! policy operation and no policy member — so the decision here is the identity-based
//! one alone.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id neither
//!   STS nor IAM holds a record for speaks for the account's own identity, which is not
//!   a principal the IAM store holds policies for — the position AWS account root
//!   credentials are in — and the account owns its resources, so such a request is
//!   allowed.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to this account, so the account's store holds no
//!   document for it; refusing on a grant this emulator cannot see would deny access AWS
//!   permits. An explicit `Deny` in a document that CAN be read still refuses, and a
//!   boundary or a session scope this emulator DOES hold still caps the grant.
//! * **An engine carrying no STS or IAM store**, where no session and no policy can
//!   exist.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for falls to the default deny. (In the
//! assembled emulator the layer that authenticates a request refuses such a credential
//! before any handler runs.)

use std::time::SystemTime;

use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::ops::types::AccessDeniedException;

/// What a refusal names as the principal of a request whose session credential has
/// already expired: that credential speaks for nobody, and the key it presented is not
/// quoted back.
const EXPIRED_CREDENTIAL_PRINCIPAL: &str = "an expired session credential";

/// The IAM action `operation` performs on this service, fully qualified.
///
/// The namespace is the signing name the request's own resolved identity carries — this
/// service's `arnNamespace` and `sigv4Name` alike — read off the request rather than
/// restated here, so the ARNs this gate builds and the actions it asks about cannot name
/// two different services.
#[must_use]
pub fn action(ctx: &::smithy_server_runtime::OperationContext<'_>, operation: &str) -> String {
    iam::iam_action(ctx.identity().signing_name(), operation)
}

/// The ARN of the data transformation profile the request addresses by `profile_id`, in
/// the Region the request was signed for.
#[must_use]
pub fn profile_resource(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    profile_id: &str,
) -> String {
    crate::state::profile_arn(&crate::state::request_region(ctx.parts()), profile_id)
}

/// The ARN of the FHIR data store the request addresses by `datastore_id`, in the Region
/// the request was signed for.
#[must_use]
pub fn datastore_resource(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    datastore_id: &str,
) -> String {
    crate::state::datastore_arn(&crate::state::request_region(ctx.parts()), datastore_id)
}

/// Authorize this request against `resource`, where `operation` is the operation's own
/// name (`smithy_server_runtime::Operation::NAME`).
///
/// `Ok(())` for a request IAM permits (and for every caller this gate does not bound,
/// see the module docs); the modelled refusal otherwise, which each operation lifts into
/// its own error channel. Call it FIRST in a handler, before this service's store is read
/// or written.
///
/// Resolving the caller goes through STS's own resolution, which first materialises the
/// session expiries the clock has already made due; that write is owed at the same
/// instant whether or not anybody called, which is why a REPORTING operation of this
/// service may take this decision too.
pub fn authorize<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    resource: &str,
) -> Result<(), AccessDeniedException> {
    let action = action(ctx, operation);
    let caller = request_caller(engine, ctx);
    match denial(&caller, &action, resource) {
        Some(message) => Err(AccessDeniedException {
            message: Some(message),
        }),
        None => Ok(()),
    }
}

/// Why the policies in force refuse `caller` the action `action` on `resource`, or
/// `None` when they permit it.
///
/// In IAM's own order: the scope a temporary credential was minted with can only refuse,
/// so its explicit deny is taken first; the account's own published credential holds no
/// IAM documents and owns its resources (see the module docs); otherwise an explicit
/// `Deny` in an identity-based document refuses, the call then needs an `Allow` about it
/// (or a grant this emulator cannot read), and finally that grant has to pass the
/// permissions boundary and the session scope — whose refusals name THEM as the document
/// that withheld it, because they need different fixes.
fn denial(caller: &Caller, action: &str, resource: &str) -> Option<String> {
    let request = iam::Request::new(action, resource, &caller.principals);
    let refusal = |reason: &str| {
        Some(iam::not_authorized_by_identity_policy(
            &caller.arn,
            action,
            resource,
            reason,
        ))
    };
    let scoped = caller.scope.decision(&request);
    if scoped == Decision::Denied {
        return refusal(iam::SESSION_POLICY_EXPLICIT_DENY);
    }
    if caller.account_credential {
        return None;
    }
    let stated = iam::identity_decision(&caller.documents, &request);
    if stated == Decision::Denied {
        return refusal(iam::IDENTITY_POLICY_EXPLICIT_DENY);
    }
    if stated != Decision::Allowed && !caller.unreadable_attachment {
        return refusal(&iam::no_identity_policy_allows(action));
    }
    // "A permissions boundary sets the maximum permissions that an identity-based policy
    // can grant" (IAM, permissions boundaries): a grant the boundary does not also allow
    // is not a permission the principal has.
    if let Some(boundary) = &caller.boundary {
        match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
            Decision::Allowed => {}
            Decision::Denied => return refusal(iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY),
            Decision::NotStated => return refusal(&iam::no_permissions_boundary_allows(action)),
        }
    }
    if scoped != Decision::Allowed {
        return refusal(&iam::no_session_policy_allows(action));
    }
    None
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone, Default)]
pub struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    arn: String,
    /// Every spelling of the principal a statement may name it by: the ARN STS reports,
    /// and the ARN of the IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// The session policy documents the mint of this credential scoped it with, as they
    /// read at the instant of this request. Empty for a credential no mint scoped.
    scope: sts_store::ScopingPolicies,
    /// Set when this request presents the account's own published credential, which holds
    /// no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal carries a policy whose document the IAM store does not hold
    /// — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

/// Who this request speaks for, with everything the policies in force on it say.
///
/// Call it before locking this service's store, so the STS and IAM stores are never
/// reached while this service's own state guard is held.
#[must_use]
pub fn request_caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
    let iam_store = sts_store::iam_state(engine);
    // A long-term access key speaks for the IAM user that holds it, which is the identity
    // STS itself reports for it; a key no store holds is the account's own published
    // credential.
    let long_term = match &iam_store {
        Some(iam_store) => sts_store::long_term_identity(Some(&iam_store.lock()), &access_key_id),
        None => sts_store::ambient_identity(),
    };
    let resolved = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_request_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
            long_term.clone(),
        )
        .map(|caller| {
            (
                caller.identity.arn.clone(),
                caller.role_arn.clone(),
                // WHOSE identity-based documents are in force for this credential, which
                // is not always the principal it speaks for: STS's one answer for it.
                caller.identity_policies_arn().to_string(),
                caller.session_policies.clone(),
            )
        }),
        // No STS store on this engine: the credential names no session, so it speaks for
        // the long-term identity it was resolved to.
        None => Ok((
            long_term.arn.clone(),
            None,
            long_term.arn.clone(),
            sts_store::SessionPolicies::default(),
        )),
    };
    // An expired session credential speaks for nobody: no documents and no principal
    // spelling, so every action it asks for falls to the default deny.
    let Ok((arn, role_arn, policies_arn, session_policies)) = resolved else {
        return Caller {
            arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
            ..Caller::default()
        };
    };
    let mut caller = Caller {
        account_credential: arn == sts_store::ambient_identity().arn,
        principals: vec![arn.clone()],
        arn,
        ..Caller::default()
    };
    // An assumed-role session is also named by the ARN of the ROLE it is a session of,
    // which is the spelling a policy uses to name the role itself.
    if let Some(role_arn) = &role_arn {
        if !caller.principals.contains(role_arn) {
            caller.principals.push(role_arn.clone());
        }
    }
    // The IAM store of the same engine, read ONCE for everything the caller may do: the
    // documents in force on its identity, the ceiling attached to it, and the documents
    // its credential was scoped with. An engine carrying no IAM store holds none of them.
    let held = iam_store.as_ref().map(|iam_store| iam_store.lock());
    if let Some(store) = held.as_deref() {
        if let Some(policies) = store.principal_policies(&policies_arn) {
            caller.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of AWS's
            // own catalog this emulator does not carry: a grant it cannot read.
            caller.unreadable_attachment = !policies.uncarried.is_empty();
        }
        caller.boundary = store.permissions_boundary_document(&policies_arn);
    }
    // What the credential itself was scoped to, read at the instant of the request so a
    // managed scoping policy edited since the mint scopes by what it says NOW.
    caller.scope = sts_store::session_scoping_documents(held.as_deref(), &session_policies);
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A caller carrying `documents` as its identity-based policies, named by `arn`.
    fn caller_with(arn: &str, documents: &[&str]) -> Caller {
        Caller {
            arn: arn.to_string(),
            principals: vec![arn.to_string()],
            documents: documents.iter().map(|text| (*text).to_string()).collect(),
            ..Caller::default()
        }
    }

    /// A document allowing `action` on every resource.
    fn allow(action: &str) -> String {
        format!(r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*"}}]}}"#)
    }

    /// RULE: a principal whose identity-based documents state nothing about the action is
    /// refused in IAM's implicit-deny wording, naming the principal, the action and the
    /// resource the request addressed — whatever the action and whatever the resource.
    ///
    /// The sentence is spelled out here rather than read back from the shared helper the
    /// gate calls, so the wording is pinned independently of it.
    #[test]
    fn an_implicit_deny_names_the_principal_the_action_and_the_resource() {
        let account = ::engine::emulator_account_id();
        // (case, the principal, the action, the resource)
        let rows: &[(&str, String, &str, String)] = &[
            (
                "an assumed-role session on a profile",
                format!("arn:aws:sts::{account}:assumed-role/profile-reader/profile-reader"),
                "healthlake:UpdateProfileWithAgent",
                format!(
                    "arn:aws:healthlake:us-east-1:{account}:dataTransformationProfile/\
                     0123456789abcdef0123456789abcdef"
                ),
            ),
            (
                "an IAM user on a data store",
                format!("arn:aws:iam::{account}:user/datastore-reader"),
                "healthlake:DeleteFHIRDatastore",
                format!("arn:aws:healthlake:eu-west-1:{account}:datastore/fhir/abc123"),
            ),
        ];
        for (case, principal, action, resource) in rows {
            let refused = denial(&caller_with(principal, &[]), action, resource);
            assert_eq!(
                refused,
                Some(format!(
                    "User: {principal} is not authorized to perform: {action} on resource: \
                     {resource} because no identity-based policy allows the {action} action"
                )),
                "case {case:?}: expected IAM's implicit-deny wording, got {refused:?}"
            );
        }
    }

    /// RULE: the decision is taken on the documents in force — an `Allow` about the
    /// request permits it, an explicit `Deny` refuses it whatever a grant says, and a
    /// grant of another action of this service leaves the request to the implicit deny.
    #[test]
    fn the_documents_in_force_decide_the_request() {
        let account = ::engine::emulator_account_id();
        let principal = format!("arn:aws:iam::{account}:user/profile-editor");
        let action = "healthlake:UpdateProfileWithAgent";
        let resource = format!(
            "arn:aws:healthlake:us-east-1:{account}:dataTransformationProfile/\
             0123456789abcdef0123456789abcdef"
        );
        let deny_beside_allow = format!(
            r#"{{"Statement":[{{"Effect":"Allow","Action":"healthlake:*","Resource":"*"}},
               {{"Effect":"Deny","Action":"{action}","Resource":"*"}}]}}"#
        );
        // (case, the documents in force, whether the call is refused)
        let rows: &[(&str, Vec<String>, bool)] = &[
            ("no document at all", Vec::new(), true),
            ("a grant of exactly the action", vec![allow(action)], false),
            (
                "a grant of every action of this service",
                vec![allow("healthlake:*")],
                false,
            ),
            (
                "a grant of another action of this service",
                vec![allow("healthlake:GetDataTransformationProfile")],
                true,
            ),
            (
                "a grant of another service's actions",
                vec![allow("s3:GetObject")],
                true,
            ),
            (
                "an explicit deny beside a service-wide allow",
                vec![deny_beside_allow.clone()],
                true,
            ),
            (
                "a grant scoped to this profile's ARN",
                vec![format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"{resource}"}}]}}"#
                )],
                false,
            ),
            (
                "a grant scoped to another profile's ARN",
                vec![format!(
                    r#"{{"Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"arn:aws:healthlake:us-east-1:{account}:dataTransformationProfile/ffffffffffffffffffffffffffffffff"}}]}}"#
                )],
                true,
            ),
        ];
        for (case, documents, refused) in rows {
            let borrowed: Vec<&str> = documents.iter().map(String::as_str).collect();
            let answered = denial(&caller_with(&principal, &borrowed), action, &resource);
            assert_eq!(
                answered.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
        }
    }

    /// RULE: the account's own published credential holds no IAM policies and owns its
    /// resources, so it is allowed — while a principal carrying a document this emulator
    /// cannot read is not refused on evidence the emulator does not have.
    #[test]
    fn the_callers_this_gate_does_not_bound_are_allowed() {
        let resource = format!(
            "arn:aws:healthlake:us-east-1:{}:dataTransformationProfile/\
             0123456789abcdef0123456789abcdef",
            ::engine::emulator_account_id()
        );
        let action = "healthlake:PublishDataTransformationProfile";
        let account = Caller {
            account_credential: true,
            ..caller_with(&sts_store::ambient_identity().arn, &[])
        };
        let unreadable = Caller {
            unreadable_attachment: true,
            ..caller_with("arn:aws:iam::000000000000:user/managed", &[])
        };
        for (case, caller) in [
            ("the account's own credential", account),
            ("an unreadable attachment", unreadable),
        ] {
            let answered = denial(&caller, action, &resource);
            assert_eq!(
                answered, None,
                "case {case:?}: expected the call to be allowed, got {answered:?}"
            );
        }
    }

    /// RULE: an expired session credential speaks for nobody, so every action it asks for
    /// falls to the default deny and the key it presented is not quoted back.
    #[test]
    fn an_expired_credential_speaks_for_nobody() {
        let action = "healthlake:StartFHIRImportJob";
        let resource = format!(
            "arn:aws:healthlake:us-east-1:{}:datastore/fhir/abc123",
            ::engine::emulator_account_id()
        );
        let expired = Caller {
            arn: EXPIRED_CREDENTIAL_PRINCIPAL.to_string(),
            ..Caller::default()
        };
        let answered = denial(&expired, action, &resource);
        assert_eq!(
            answered,
            Some(format!(
                "User: {EXPIRED_CREDENTIAL_PRINCIPAL} is not authorized to perform: {action} on \
                 resource: {resource} because no identity-based policy allows the {action} action"
            )),
            "case \"an expired credential\": expected the default deny, got {answered:?}"
        );
    }
}
