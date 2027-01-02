// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller of a request perform the action it asks for, on
//! the resource that request acts on.
//!
//! AWS decides authorization at the IAM layer, ahead of the service writing
//! anything, so a caller whose identity-based policies do not grant the action on
//! that resource is refused rather than served — and nothing is minted for it.
//! `AccessDeniedException` (HTTP 403, "The caller does not have the permissions
//! required to perform the operation") is a SERVICE-COMMON error of this model
//! (`smithy_query(query="service_info")` lists it under `common_errors`), so it
//! is the answer such a caller reads, worded as this service words every
//! permission refusal ([`super::ACCESS_DENIED_MESSAGE`]).
//!
//! WHICH RESOURCE a call is judged against is the resource it acts on, as THIS
//! SERVICE holds it: a subscriber is held under
//! `…:subscriber/<name>/<id>` ([`super::subscriber_arn`]), the id segment
//! included, so a create is judged against the ARN it is about to mint and every
//! later call against the ARN it minted. A policy statement's `Resource` element
//! is matched against that whole ARN, which is why a grant that stops at a
//! subscriber's NAME covers no call on that subscriber while one whose pattern
//! also spans the id segment does.
//!
//! Three pieces, each held in exactly one place:
//!
//! 1. **who** — the principal the request's access key id speaks for: the session
//!    STS minted that key for (`resolve_caller`, the same record
//!    `sts:GetCallerIdentity` answers from, so the principal judged is the one the
//!    caller reads back for the credentials it signed with), else the IAM user
//!    that owns the long-term key, else the account's own published credential;
//! 2. **what it may do** — the identity-based policy documents the IAM store
//!    holds for that principal and the permissions boundary that caps them, read
//!    through the IAM service's OWN accessors (`principal_policies`,
//!    `permissions_boundary_document`), where the collection rule lives — so a
//!    document `iam:PutRolePolicy` wrote takes effect on the next request and
//!    deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the ONE shared
//!    evaluation of those documents against `(action, resource)`, so this service
//!    and every other one handed the same documents answer alike: an explicit
//!    `Deny` wins, otherwise an `Allow` about the request grants it, and with
//!    neither the request falls to IAM's default deny.
//!
//! Only the store LOOKUPS live here; neither the decision nor the ARN readings
//! do. The lookups stay in this crate for the reason every other gate in this
//! tree keeps theirs there: hoisting them into `service-common` would make every
//! service that depends on that crate link the IAM and STS service crates.
//!
//! A call that carries CONDITION KEYS of its own — a publish, whose keys are
//! properties of the event being published
//! ([`super::PUBLICATION_CONDITION_KEYS`]) — is decided through
//! [`Caller::may_in_context`], which hands those keys to the same evaluation: a
//! statement's `Condition` is what scopes a grant more narrowly than its action
//! and resource elements do, so a call the keys exclude is not a call the
//! policies in force permit.
//!
//! The resource-based policies this service publishes (`PutResourcePolicy`) are
//! not part of this decision: such a document grants principals OUTSIDE this
//! account, while the requests judged here are signed by a credential of this
//! account, whose grants are its identity's.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id
//!   neither STS nor IAM holds a record for resolves to the account's own
//!   identity, which is not a principal the IAM store holds policies for — the
//!   position AWS account root credentials are in. Such a request is allowed.
//! * **A principal holding an attachment this emulator cannot read.** An
//!   AWS-managed policy belongs to AWS rather than to this account, so the IAM
//!   store holds no document for it; refusing on a grant this emulator cannot see
//!   would deny access AWS permits. An explicit `Deny` in a document that CAN be
//!   read still refuses, and a permissions boundary the store DOES hold still
//!   caps the grant.
//! * **An engine carrying no IAM store**, where no principal can hold a policy at
//!   all.
//!
//! An expired session credential speaks for nobody: it carries no documents and
//! no principal spelling, so every action it asks for falls to the default deny.
//!
//! Nothing here writes to this service's store. Resolving the caller goes through
//! STS's own `resolve_caller`, which first materialises the session expiries the
//! clock has already made due — a write owed at the same instant whether or not
//! anybody called.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

use crate::service::types_local::AccessDeniedException;

/// The principal a request speaks for, and everything a decision about it is made
/// from.
///
/// Resolved ONCE per request, before the handler takes this service's own store,
/// so a decision taken under that lock reads nothing but what is held here.
#[derive(Debug, Clone)]
pub struct Caller {
    /// Every spelling of the principal: the session ARN STS reports, and the ARN
    /// of the IAM role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one
    /// whose document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential,
    /// which holds no IAM policies (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store
    /// does not hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether IAM lets this caller perform `operation` on `resource`.
    ///
    /// `operation` is the operation's own name
    /// ([`smithy_server_runtime::Operation::NAME`]) and `resource` the ARN of the
    /// resource the call acts on — for a create, the ARN it is about to mint.
    ///
    /// `Ok(())` for a request IAM permits (and for every caller this gate does
    /// not bound, see the module docs); otherwise the modelled refusal each
    /// operation returns as its own, worded as this service words every
    /// permission refusal.
    pub fn may(&self, operation: &str, resource: &str) -> Result<(), AccessDeniedException> {
        self.may_in_context(operation, resource, &[], &[])
    }

    /// The same decision for a call whose CONDITION CONTEXT the request itself
    /// supplies: `context` is the `(key, value)` pair per condition key this call
    /// carries a value for, and `published` every key the call models — whether
    /// or not it carries a value for each — so a clause over one of them is
    /// decided rather than left undecided.
    ///
    /// A statement's `Condition` is what scopes a grant more narrowly than the
    /// action and the resource do, so a call the keys exclude is a call the
    /// policies in force do not permit, and is refused exactly as one no
    /// statement covers at all.
    pub fn may_in_context(
        &self,
        operation: &str,
        resource: &str,
        context: &[(String, String)],
        published: &[&str],
    ) -> Result<(), AccessDeniedException> {
        if self.decision(operation, resource, context, published) == Decision::Allowed {
            return Ok(());
        }
        Err(AccessDeniedException {
            message: Some(super::ACCESS_DENIED_MESSAGE.to_string()),
        })
    }

    /// What IAM decides about `operation` on `resource` for this caller, in the
    /// condition context `context`/`published` describes:
    /// [`Decision::Allowed`] only where the policies in force allow it.
    ///
    /// An explicit `Deny` is taken FIRST, so a document that CAN be read refuses
    /// the request whatever else the principal carries — including a grant this
    /// emulator cannot read, which only lifts the DEFAULT deny of a request no
    /// readable statement allows.
    fn decision(
        &self,
        operation: &str,
        resource: &str,
        context: &[(String, String)],
        published: &[&str],
    ) -> Decision {
        // An IAM action of this service is `<arnNamespace>:<OperationName>`, and
        // this service's `arnNamespace` is the same string its ARNs spell
        // (`smithy_query(query="service_info")`), so there is one source for both.
        let action = iam::iam_action(super::ARN_SERVICE, operation);
        // The principal spellings travel with the request because that is what a
        // statement's `Principal` element would be matched against; an
        // identity-based document states no such element, so the decision rests
        // on the action and the resource.
        let request = iam::Request::new(&action, resource, &self.principals)
            .with_context(context)
            .with_published_keys(published);
        let identity_said = iam::identity_decision(&self.documents, &request);
        if identity_said == Decision::Denied {
            return Decision::Denied;
        }
        if !(iam::is_allowed(identity_said, Decision::NotStated) || self.identity_is_unbounded()) {
            return Decision::NotStated;
        }
        // "A permissions boundary sets the maximum permissions that an
        // identity-based policy can grant" (IAM, permissions boundaries): a grant
        // the boundary does not also allow is not a permission the principal has.
        // The account's own credential carries none.
        match &self.boundary {
            None => Decision::Allowed,
            Some(boundary) => iam::identity_decision(::std::slice::from_ref(boundary), &request),
        }
    }

    /// Whether nothing the identity-based decision found can refuse this caller
    /// once no readable document DENIES the action: the account's own credential,
    /// which holds no IAM policies, or a principal carrying a grant this emulator
    /// cannot read.
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM
    /// service's own accessors: the documents in force on it, whether it carries
    /// an attachment whose document this emulator cannot read, and the
    /// permissions boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry
            // of AWS's own catalog this emulator does not carry: a grant it
            // cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based policies in
/// force on it.
///
/// Called with the handler's `&*self.engine` BEFORE this service's own store is
/// taken, so the IAM and STS stores are never read under it.
pub fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let identity = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
        ),
        // No STS store on this engine: the only identity a request can present is
        // the account's own published credential.
        None => Ok(sts_store::ambient_identity()),
    };
    let Ok(identity) = identity else {
        // The session credential has expired, so it speaks for nobody: no
        // documents and no principal spelling, so every action it asks for falls
        // to the default deny. In the assembled emulator the layer that
        // authenticates a request refuses an expired credential before any
        // handler runs.
        return Caller {
            principals: Vec::new(),
            documents: Vec::new(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        };
    };

    let mut caller = Caller {
        account_credential: identity.arn == sts_store::ambient_identity().arn,
        principals: vec![identity.arn.clone()],
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key
    // it never minted is the account's ambient identity — but IAM's store maps an
    // access key id to the user that owns it (`access_keys`, the map IAM's own
    // `GetUser` resolves a caller through), so a request signed with one speaks
    // for THAT user and is judged on the user's policies rather than served as the
    // account. A key the IAM store does not hold either really is the account's
    // own published credential.
    let mut principal_arn = identity.arn;
    if caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            principal_arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) =
        ::service_common::iam_role::assumed_role_session_role_name(&principal_arn)
    {
        // An assumed-role session's permissions are the ROLE's, and the role is
        // addressed by the ARN the account holds it under — which carries its
        // PATH, where the session ARN does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            let role_arn = held.arn.clone();
            caller.principals.push(role_arn.clone());
            caller.read_policies_of(&store, &role_arn);
        }
    } else if ::service_common::iam_role::user_name(&principal_arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        caller.read_policies_of(&store, &principal_arn);
    }
    caller
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A caller carrying `documents` as the policies in force on it, standing for
    /// a principal the IAM store holds — the only input the decision reads.
    fn principal(documents: &[&str]) -> Caller {
        Caller {
            principals: vec![format!(
                "arn:aws:iam::{}:role/probe",
                ::engine::emulator_account_id()
            )],
            documents: documents.iter().map(|text| (*text).to_string()).collect(),
            boundary: None,
            account_credential: false,
            unreadable_attachment: false,
        }
    }

    /// The ARN this service holds a subscriber under, for a decision to be taken
    /// against.
    fn subscriber(name: &str, id: &str) -> String {
        super::super::subscriber_arn("us-west-2", name, id)
    }

    /// A policy allowing `CreateSubscriber` on `resource` and nothing else.
    fn grant(resource: &str) -> String {
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
             "Action":"events:CreateSubscriber","Resource":"{resource}"}}]}}"#
        )
    }

    /// RULE: a call on a subscriber is judged against the ARN this service holds
    /// it under, `subscriber/<name>/<id>` — so a grant whose `Resource` stops at
    /// the name covers it not at all, while one whose pattern also spans the id
    /// segment does.
    #[test]
    fn a_grant_stopping_at_the_name_covers_no_call_on_the_subscriber() {
        let id = "abcdefghijklmnopqrstuvwxy";
        let arn = subscriber("orders-feed", id);
        let account = ::engine::emulator_account_id();
        let rows: [(&str, String, bool); 6] = [
            (
                "a grant stopping at the subscriber's name",
                grant(&format!(
                    "arn:aws:events:us-west-2:{account}:subscriber/orders-feed"
                )),
                false,
            ),
            (
                "a grant spanning the id segment of that name",
                grant(&format!(
                    "arn:aws:events:us-west-2:{account}:subscriber/orders-feed/*"
                )),
                true,
            ),
            (
                "a prefix grant spanning name and id",
                grant(&format!(
                    "arn:aws:events:us-west-2:{account}:subscriber/orders-*/*"
                )),
                true,
            ),
            ("a grant on every resource", grant("*"), true),
            (
                "a grant on another subscriber's name",
                grant(&format!(
                    "arn:aws:events:us-west-2:{account}:subscriber/other-feed/*"
                )),
                false,
            ),
            (
                "an explicit deny beside a grant on every resource",
                r#"{"Version":"2012-10-17","Statement":[
                 {"Effect":"Allow","Action":"events:*","Resource":"*"},
                 {"Effect":"Deny","Action":"events:CreateSubscriber","Resource":"*"}]}"#
                    .to_string(),
                false,
            ),
        ];
        for (case, document, allowed) in rows {
            let decided = principal(&[document.as_str()]).may("CreateSubscriber", &arn);
            assert_eq!(
                decided.is_ok(),
                allowed,
                "case {case:?}: expected allowed={allowed} for {arn}, got {decided:?}"
            );
            if let Err(refusal) = decided {
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(super::super::ACCESS_DENIED_MESSAGE),
                    "case {case:?}: expected this service's permission refusal, got {:?}",
                    refusal.message
                );
            }
        }
    }

    /// RULE: the action asked about is `events:<OperationName>`, so a statement
    /// scoped to this service's actions covers every operation of it and nothing
    /// outside it, and a grant for another operation grants nothing.
    #[test]
    fn the_action_asked_about_is_this_services_namespaced_operation() {
        let arn = subscriber("orders-feed", "abcdefghijklmnopqrstuvwxy");
        let rows: [(&str, &str, bool); 4] = [
            ("every action of this service", r#""events:*""#, true),
            (
                "this operation by name",
                r#""events:CreateSubscriber""#,
                true,
            ),
            ("another operation of this service", r#""events:DeleteSubscriber""#, false),
            ("the same operation of another service", r#""eventsv2:CreateSubscriber""#, false),
        ];
        for (case, action, allowed) in rows {
            let document = format!(
                r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
                 "Action":{action},"Resource":"*"}}]}}"#
            );
            let decided = principal(&[document.as_str()]).may("CreateSubscriber", &arn);
            assert_eq!(
                decided.is_ok(),
                allowed,
                "case {case:?}: expected allowed={allowed} for action {action}, got {decided:?}"
            );
        }
    }

    /// RULE: a principal whose readable policies say nothing about the action
    /// falls to IAM's default deny, while the account's own published credential
    /// and a principal carrying a grant this emulator cannot read are not bounded
    /// by it.
    #[test]
    fn a_principal_no_readable_policy_allows_falls_to_the_default_deny() {
        let arn = subscriber("orders-feed", "abcdefghijklmnopqrstuvwxy");
        let mut unreadable = principal(&[]);
        unreadable.unreadable_attachment = true;
        let mut account = principal(&[]);
        account.account_credential = true;
        let rows: [(&str, Caller, bool); 4] = [
            ("a principal holding no policy at all", principal(&[]), false),
            (
                "a principal whose policy is about another service",
                principal(&[
                    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
                     "Action":"sqs:SendMessage","Resource":"*"}]}"#,
                ]),
                false,
            ),
            (
                "a principal carrying a grant this emulator cannot read",
                unreadable,
                true,
            ),
            ("the account's own published credential", account, true),
        ];
        for (case, caller, allowed) in rows {
            let decided = caller.may("CreateSubscriber", &arn);
            assert_eq!(
                decided.is_ok(),
                allowed,
                "case {case:?}: expected allowed={allowed}, got {decided:?}"
            );
        }
    }

    /// RULE: a permissions boundary caps what the identity-based policies grant,
    /// so a grant the boundary does not also allow is not a permission the
    /// principal has.
    #[test]
    fn a_permissions_boundary_caps_the_grant() {
        let arn = subscriber("orders-feed", "abcdefghijklmnopqrstuvwxy");
        let rows: [(&str, Option<&str>, bool); 3] = [
            ("no boundary at all", None, true),
            (
                "a boundary allowing this action",
                Some(r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
                 "Action":"events:*","Resource":"*"}]}"#),
                true,
            ),
            (
                "a boundary that allows only another action",
                Some(r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
                 "Action":"events:DescribeSubscriber","Resource":"*"}]}"#),
                false,
            ),
        ];
        for (case, boundary, allowed) in rows {
            let mut caller = principal(&[grant("*").as_str()]);
            caller.boundary = boundary.map(ToString::to_string);
            let decided = caller.may("CreateSubscriber", &arn);
            assert_eq!(
                decided.is_ok(),
                allowed,
                "case {case:?}: expected allowed={allowed}, got {decided:?}"
            );
        }
    }
}
