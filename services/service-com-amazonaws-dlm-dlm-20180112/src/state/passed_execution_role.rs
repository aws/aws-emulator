// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may HAND Amazon Data Lifecycle Manager the `ExecutionRoleArn`
//! its request names.
//!
//! ## The rule
//!
//! `ExecutionRoleArn` is "the Amazon Resource Name (ARN) of the IAM role used to run
//! the operations specified by the lifecycle policy"
//! (`smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
//! member="ExecutionRoleArn")`), so a request that names one asks this service to act
//! AS that role later. Handing a role to a service is the IAM action
//! [`PASS_ROLE_ACTION`], performed on the ROLE rather than on anything this service
//! publishes, and AWS keeps it separate from the permission to make the call itself —
//! "to pass a role to a service, a user must have permission to pass the role to the
//! service". A caller whose identity-based documents allow every action of this
//! service but say nothing about that hand-over is therefore refused, and NOTHING of
//! the request is applied: no policy is created, and a policy being updated keeps the
//! execution role it already holds. Without that separation any principal that may
//! write a lifecycle policy could make this service assume any role of the account,
//! which is the privilege escalation AWS closes here.
//!
//! The question is asked of EVERY request that names an `ExecutionRoleArn` — both
//! writers of one — and it is asked of the VALUE the request carries, so an update
//! that replaces a policy's execution role is decided on the NEW role rather than on
//! the one the policy already held.
//!
//! The condition context carries [`PASSED_TO_SERVICE_KEY`], whose value is the service
//! principal the role is handed TO, so a grant written against that key decides this
//! hand-over and withholds the same role being handed to another service.
//!
//! ## The three pieces
//!
//! 1. **who** — the principal the request's access key id speaks for: the role SESSION
//!    a temporary credential was minted for, read from the IAM store's own record of
//!    it, else the IAM user that owns the long-term key, else the account's own
//!    published credential;
//! 2. **what it may do** — the identity-based documents the IAM store holds for that
//!    principal and the permissions boundary that caps them, read through the IAM
//!    service's own accessors, so a document written by `iam:PutRolePolicy` takes
//!    effect on the next request and deleting it lifts it again;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's ONE
//!    evaluation of those documents against `(action, resource, condition context)`,
//!    so this service and every other one handed the same documents answer alike.
//!
//! Only the store LOOKUPS live here; the evaluation and the wording of the refusal are
//! the shared crate's.
//!
//! ## The callers this gate does not bound
//!
//! * **The account's own published credential.** A request whose access key id the IAM
//!   store holds no record for resolves to the account's own identity, which is not a
//!   principal that store holds documents for — the position AWS account root
//!   credentials are in. Such a request is allowed, which is also what lets one
//!   emulated service act on a caller's behalf.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-managed
//!   policy belongs to AWS rather than to this account, so the store holds no document
//!   for it; refusing on a grant this emulator cannot see would deny access AWS
//!   permits. An explicit `Deny` in a document that CAN be read still refuses, and a
//!   permissions boundary the store DOES hold still caps the grant.
//! * **An engine carrying no IAM store**, where no principal and no document can exist.
//!
//! LOCK ORDER: the IAM store's lock is taken and released before this service's own
//! store is reached — this decision runs ahead of the handler, so no request holds the
//! two at once. A READ of both stores: nothing here writes.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The IAM action a caller performs by handing a role to a service, in IAM's own
/// action namespace rather than this service's, because the resource it is performed
/// on is the ROLE.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The service principal Amazon Data Lifecycle Manager assumes an execution role as:
/// this service's endpoint prefix in the `<prefix>.amazonaws.com` form
/// (`smithy_query(query="service_info")` reports `dlm` as the endpoint prefix, the
/// SigV4 signing name and the ARN namespace alike).
pub const SERVICE_PRINCIPAL: &str = "dlm.amazonaws.com";

/// The condition key naming the service a role is being handed to — the one AWS
/// publishes for this action, so a grant can be scoped to the service principals the
/// account means a role to be usable by.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The condition keys a hand-over DECLARES it models: the service the role goes to is
/// known in full, which is what lets a clause written with IAM's `IfExists` suffix, or
/// a negated clause, be answered. A key outside this set leaves its statement
/// undecided, which never grants and never weakens a deny.
const PASS_ROLE_CONDITION_KEYS: [&str; 1] = [PASSED_TO_SERVICE_KEY];

/// Why passing `execution_role_arn` is denied, or `None` when the caller may pass it.
///
/// Amazon Data Lifecycle Manager assumes the role the request names, so every
/// operation that takes an `ExecutionRoleArn` first authorizes [`PASS_ROLE_ACTION`]
/// for it. That authorization is about the role the ARN DENOTES, so it can only be
/// asked of a value that denotes an IAM principal at all: an `ExecutionRoleArn` that
/// is not a well-formed IAM ARN is left to the member's own `@pattern`, which refuses
/// it as a malformed request instead.
///
/// Of the IAM ARNs, two cannot be passed whatever the caller holds: one in another
/// account (Amazon Data Lifecycle Manager has no cross-account trust), and one that
/// does not denote a role (a user, a group, an instance profile — `iam:PassRole` has
/// no role to grant). The account is checked first, which is the order AWS answers in
/// for an ARN that is both. A value that does denote a role of this account is then
/// the IAM question this module's docs state.
#[must_use]
pub fn pass_role_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    execution_role_arn: &str,
) -> Option<String> {
    let (account, resource) = super::iam_arn_parts(execution_role_arn)?;
    if account != ::engine::emulator_account_id() {
        return Some(super::CROSS_ACCOUNT_PASS_ROLE_DENIED.to_string());
    }
    let names_a_role = resource
        .strip_prefix("role/")
        .is_some_and(|name| !name.is_empty());
    if !names_a_role {
        return Some(super::not_an_iam_role(execution_role_arn));
    }
    withheld(engine, ctx, execution_role_arn)
}

/// The sentence IAM refuses the hand-over of `role_arn` with, or `None` when the
/// documents in force on the calling principal permit it.
///
/// IAM's own evaluation ORDER: an explicit `Deny` in a document that CAN be read
/// refuses the hand-over whatever else the principal carries; then a GRANT is needed,
/// which is an identity-based allow or a caller this gate does not bound
/// ([`Caller::unbounded`]); then the permissions boundary caps it — "a permissions
/// boundary sets the maximum permissions that an identity-based policy can grant"
/// (IAM, permissions boundaries) — taking permissions away and granting none of its
/// own.
///
/// Asked with NO store of this service held, and BEFORE anything is resolved or
/// written, so a refused request leaves the state exactly as it was. Whether the
/// account HOLDS that role is not asked: IAM decides the hand-over before the service
/// looks at anything the request names, so a refused caller reads that it is not
/// authorized whether or not the role exists.
fn withheld<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    role_arn: &str,
) -> Option<String> {
    let caller = caller(engine, ctx);
    // Nothing this gate can read bears on the request: no document that could deny it,
    // no boundary that could cap it, and a credential it does not bound.
    if caller.documents.is_empty() && caller.boundary.is_none() && caller.unbounded() {
        return None;
    }
    // The principal spellings travel with the request because that is what a
    // statement's `Principal` element would be matched against; an identity-based
    // document states no such element, and a role carries no resource-based policy
    // that could grant this (its trust policy says who may ASSUME it, which is a
    // different question), so the decision rests on the action, the resource and the
    // condition context.
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        SERVICE_PRINCIPAL.to_string(),
    )];
    let request = iam::Request::new(PASS_ROLE_ACTION, role_arn, &caller.principals)
        .with_context(&context)
        .with_published_keys(&PASS_ROLE_CONDITION_KEYS);
    let stated = iam::identity_decision(&caller.documents, &request);
    // Taken FIRST, so an explicit `Deny` in a document that CAN be read refuses the
    // hand-over whatever else the principal carries — including a grant this emulator
    // cannot read, which only lifts the DEFAULT deny of a request no readable
    // statement allows.
    if stated == Decision::Denied {
        return Some(refusal(&caller, role_arn, iam::IDENTITY_POLICY_EXPLICIT_DENY));
    }
    if !(iam::is_allowed(stated, Decision::NotStated) || caller.unbounded()) {
        return Some(refusal(
            &caller,
            role_arn,
            &iam::no_identity_policy_allows(PASS_ROLE_ACTION),
        ));
    }
    // The account's own credential carries no boundary.
    let boundary = caller.boundary.as_ref()?;
    let reason = match iam::identity_decision(::std::slice::from_ref(boundary), &request) {
        Decision::Allowed => return None,
        // An explicit deny is a fact about the boundary document, so the refusal names
        // it; a boundary that merely states nothing withheld the grant the
        // identity-based documents gave.
        Decision::Denied => iam::PERMISSIONS_BOUNDARY_EXPLICIT_DENY.to_string(),
        Decision::NotStated => iam::no_permissions_boundary_allows(PASS_ROLE_ACTION),
    };
    Some(refusal(&caller, role_arn, &reason))
}

/// The refusal IAM states an authorization failure with: who was refused, which
/// action, on which resource, and which of IAM's rules refused it.
///
/// The tree's one wording of an identity-based authorization failure
/// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]), called
/// rather than written again. Every value in it comes from the request and from the
/// stored documents — the principal from the credential the request presented, the
/// action from what this gate asked about, the resource from the ARN the request
/// carried.
fn refusal(caller: &Caller, role_arn: &str, reason: &str) -> String {
    iam::not_authorized_by_identity_policy(&caller.arn, PASS_ROLE_ACTION, role_arn, reason)
}

/// The principal a request speaks for, and everything the decision is made from.
#[derive(Debug, Clone)]
struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal
    /// names.
    arn: String,
    /// Every spelling of the principal: the session's own ARN, and the ARN of the IAM
    /// role behind an assumed-role session.
    principals: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    documents: Vec<String>,
    /// The permissions boundary in force on the principal, when it carries one whose
    /// document this emulator holds.
    boundary: Option<String>,
    /// Set when this request presents the account's own published credential, which
    /// holds no IAM documents (see the module docs).
    account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does
    /// not hold — an AWS-managed policy (see the module docs).
    unreadable_attachment: bool,
}

impl Caller {
    /// Whether nothing the identity-based decision found can refuse this caller once no
    /// readable document DENIES the action: the account's own published credential,
    /// which holds no IAM documents, or a principal carrying a grant this emulator
    /// cannot read.
    fn unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM
    /// service's own accessors: the documents in force on it, whether it carries an
    /// attachment whose document this emulator cannot read, and the permissions
    /// boundary that caps it.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            // An attachment the collection resolved no document for is an entry of
            // AWS's own catalog this emulator does not carry: a grant it cannot read.
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
        self.boundary = store.permissions_boundary_document(identity_arn);
    }
}

/// The principal this request speaks for, with the identity-based documents in force on
/// it.
fn caller<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    let ambient = ::service_common::caller_principal::ambient_user_arn();
    let mut caller = Caller {
        account_credential: true,
        principals: vec![ambient.clone()],
        arn: ambient,
        documents: Vec::new(),
        boundary: None,
        unreadable_attachment: false,
    };
    // No IAM store on this engine: no principal and no document can exist, so nothing
    // can be judged and the caller is left unbounded (see the module docs) — whatever
    // credential it presented.
    let Some(iam) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam.lock();
    // A TEMPORARY credential of a role session: "the temporary security credentials …
    // have the permissions of the role" (`AssumeRole`), so the principal is the session
    // and the documents are the ROLE's, under the ARN the account holds the role by —
    // which carries its PATH, where the session ARN does not.
    if let Some(session) = store.role_session(&access_key_id, iam_store::now()) {
        let session_arn = session.session_arn.clone();
        let role_arn = session.role_arn.clone();
        caller.account_credential = false;
        caller.arn = session_arn.clone();
        caller.principals = vec![session_arn, role_arn.clone()];
        caller.read_policies_of(&store, &role_arn);
        return caller;
    }
    // IAM's store maps an access key id to the user that owns it (`access_keys`, the
    // map IAM's own `GetUser` resolves a caller through), so a request signed with one
    // speaks for THAT user and is judged on the user's documents. A key that store does
    // not hold is the account's own published credential.
    if let Some(user) = store
        .access_keys
        .get(&access_key_id)
        .and_then(|record| store.users.get(&record.user_key))
    {
        let user_arn = user.arn.clone();
        caller.account_credential = false;
        caller.arn = user_arn.clone();
        caller.principals = vec![user_arn.clone()];
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}
