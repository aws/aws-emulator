// SPDX-License-Identifier: CC0-1.0

//! Who a request to this service speaks for, and whether the authorities in force let it
//! do what it asks.
//!
//! KMS is one of the services whose permission model is not "the caller is the account":
//! a request's permission comes from one of THREE authorities, and a request none of them
//! allows is refused with `AccessDeniedException` (HTTP 400) before anything is read or
//! written:
//!
//! 1. the KEY's own key policy, the resource-based document the key carries
//!    ([`super::Cmk::policy`], which `CreateKey`/`PutKeyPolicy` wrote);
//! 2. the calling principal's IDENTITY-based policies, read out of the IAM store;
//! 3. the GRANTS on that key the caller holds — the ones whose grantee principal is the
//!    caller, and the ones the request presents a grant token for. "Grants are an
//!    alternative to key policies" and they are withdrawn by `RetireGrant` /
//!    `RevokeGrant`, so the authority disappears from the very next request.
//!
//! What those three GRANT is then capped by what the CREDENTIAL itself was scoped to: the
//! session policies its mint passed, which the token service holds on the session the access
//! key id names ([`Caller::scope`]). They grant nothing of their own — "the resulting
//! session's permissions are the intersection of the role's identity-based policies and the
//! session policies" (`AssumeRoleRequest$Policy`) — so a use of a key the scope does not
//! allow is refused even where an authority above allows it, and the refusal names the scope
//! as the document that withheld the grant ([`no_session_policy_message`]). A long-term
//! access key, and a session no mint scoped, is capped by nothing.
//!
//! A grant token a request PRESENTS is an ADDITIONAL source of permission and never a
//! restriction of the ones already in force: "use a grant token when your permission to
//! call this operation comes from a new grant that has not yet achieved eventual
//! consistency"
//! (`smithy_query(query="doc",shape="CreateGrantResponse",member="GrantToken")`), so the
//! grants its tokens name are judged BESIDE the three authorities above rather than in
//! place of them, and a token naming a grant that does not cover the request takes none of
//! the permission already in force away. See [`authorize`].
//!
//! An operation that names NO key has no key policy to ask, so only the second authority
//! is in force: its permission comes from the calling principal's identity-based policies
//! alone, over the whole service in this Region ([`authorize_account_action`]).
//!
//! The pieces, each held in exactly one place — the same shape every other service's own
//! `state/authorization.rs` takes, because this is one rule and not several:
//!
//! * **who** — the principal the request's access key id speaks for: the session STS
//!   minted that key for (the same place `sts:GetCallerIdentity` answers from), else the
//!   IAM user that owns the long-term key, else the account's own published credential.
//!   Resolving it materialises the session expiries the clock has already made due, a
//!   write owed at that instant whether or not anybody called.
//! * **the documents** — the key policy out of this service's own store, and the
//!   principal's inline and attached policies out of IAM's own store, read through IAM's
//!   OWN `principal_policies` accessor — where the collection rule lives — so this service
//!   sees exactly what those handlers put in force, including the default version of an
//!   attached policy whether AWS or this account owns it. WHICH identity carries them is the
//!   token service's own answer for the credential
//!   (`sts_store::Caller::identity_policies_arn`): the ROLE behind an assumed-role session,
//!   and the IAM USER whose long-term credentials minted a federated-user session, since a
//!   federated user is no IAM identity and carries no document of its own.
//! * **the scope** — the session policies the mint of the credential passed, read through
//!   the one resolution of them every service shares
//!   (`sts_store::session_scoping_documents`), which cap those documents without granting
//!   anything ([`Caller::scope`]).
//! * **the decision** — [`::service_common::iam_authorization`], the tree's ONE
//!   evaluation of policy documents against `(action, resource, principal)`, so this
//!   service and every other one handed the same document decide alike.
//!
//! ## Why a statement naming the ACCOUNT is not a grant on its own
//!
//! The default key policy "gives the Amazon Web Services account that owns the KMS key
//! permission to use it in all cryptographic operations"
//! (`smithy_query(query="doc",shape="CreateKeyRequest",member="Policy")`) by naming the
//! account's root user. Such a statement DELEGATES the decision to that account's own
//! identity-based policies rather than granting to every principal in the account: a
//! principal whose identity policies say nothing is not allowed by it, while the
//! account's own credential — which no identity policy governs — is. A statement naming
//! the principal ITSELF grants outright. The two principal spellings that express that
//! split are the shared evaluator's ([`iam::account_principals`]); a DENY is decided
//! against both sets at once, because denying an account denies each of its principals.
//!
//! ## The callers that are not IAM principals
//!
//! * **The account's own published credential.** A request whose access key id neither
//!   STS nor IAM holds a record for speaks for the account itself, which holds no
//!   identity policies — the position AWS account root credentials are in. It is the
//!   standing of the identity whose DOCUMENTS are in force
//!   (`sts_store::identity_is_account_credential`), so a session that credential minted
//!   stands in the same position: nothing identity-based withholds its actions, and what it
//!   may do is what the scope its mint passed allows — which is what a refusal of a request
//!   outside that scope names.
//! * **A principal holding an attachment this emulator cannot read.** An AWS-MANAGED
//!   policy AWS publishes but this emulator's catalog does not carry has no document in
//!   the store, so refusing on evidence this emulator does not have would deny access AWS
//!   permits. A policy the store DOES resolve a document for — an account-owned one, or a
//!   published AWS-managed one — is read like any other document and bounds the principal
//!   as it is written.
//! * **An AWS SERVICE acting for one of its own resources.** A cryptographic operation
//!   another service performs as its OWN service principal — CloudFront opening the bytes
//!   of an origin object for a fetch its origin access control signed — is made by no
//!   principal of this account at all ([`Caller::service_principal`]): it holds no
//!   identity-based policies and naming the account grants it nothing, so the key policy is
//!   the whole decision, and what it carries beside its principal is the resource it acts
//!   for.
//!
//! An expired session credential speaks for nobody: it carries no documents and no
//! principal spelling, so every action it asks for is refused.
//!
//! ## The condition keys a statement is judged under
//!
//! A statement applies to a request only when the `Condition` block it carries holds for
//! that request, whichever effect it states — so a statement scoped to one principal
//! governs that principal alone, and one scoped to an encryption-context entry governs the
//! requests carrying that entry alone. The keys this gate can answer EXACTLY are the ones
//! whose value the REQUEST itself carries, and they are in the request context of every
//! call ([`request_conditions`]): the ARN of the principal that made the request and the
//! account it belongs to, whether the request arrived over TLS — which every request here
//! did — and one key per entry of the request's encryption context, beside
//! the multi-valued key naming those entries. The encryption-context family is answered for
//! as a WHOLE, so a clause over an entry the request does not carry is decided as absent
//! rather than left undecided. `kms:ViaService` is answered for the requests that have a
//! value for it — the ones another service makes on the caller's behalf, which either arrive
//! here in a forward access session that names the service they came through ([`caller`]) or,
//! where the calling service judges the use of the key itself, name it through
//! [`RequestedUse::through_service`] — and for a request a caller makes directly to this
//! service there is no such value, so it is left unpublished there. A
//! request another service makes as its own service principal answers instead for
//! `aws:SourceArn` and `aws:SourceAccount` — the keys a grant to such a principal is scoped
//! by — and for no principal ARN, since no IAM entity made it. Every
//! other key is left unpublished too, so a statement naming one stays undecided and the
//! shared evaluator reads it fail-closed.

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;
use ::service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations_store;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The global condition keys that name the PRINCIPAL a request was signed by, which this
/// gate answers exactly: "aws:PrincipalArn — the ARN of the principal that made the
/// request" and "aws:PrincipalAccount — the account the principal belongs to" (IAM's
/// global condition keys).
const PRINCIPAL_ARN_KEY: &str = "aws:PrincipalArn";
const PRINCIPAL_ACCOUNT_KEY: &str = "aws:PrincipalAccount";

/// The global condition key naming the organization the CALLING principal's account belongs
/// to: "aws:PrincipalOrgID — the identifier of the organization in AWS Organizations to which
/// the requesting principal belongs" (IAM's global condition keys), which is what a key policy
/// confining a key to one organization is written over.
const PRINCIPAL_ORG_ID_KEY: &str = "aws:PrincipalOrgID";

/// The global condition key naming the organization the account that OWNS the addressed
/// resource belongs to: "aws:ResourceOrgID — the identifier of the organization in AWS
/// Organizations to which the accessed resource belongs", the other operand of that same
/// perimeter comparison.
///
/// Every key, alias and grant this service holds belongs to the one account this emulator
/// serves, so the owner of the resource a decision is taken about IS that account and both
/// keys carry one organization — the same reading [`CALLER_ACCOUNT_KEY`] is answered under.
const RESOURCE_ORG_ID_KEY: &str = "aws:ResourceOrgID";

/// The condition-key FAMILY naming one entry of the request's encryption context:
/// "kms:EncryptionContext:<context-key> … compares the encryption context pair in the
/// request with the pair specified in the policy" (KMS's own condition keys). The family is
/// published WHOLE, because this gate holds the request's entire encryption context — empty
/// for a request that carries none — and can therefore answer for any member of it,
/// including answering that the request carries no value for that member.
const ENCRYPTION_CONTEXT_KEY_FAMILY: &str = "kms:EncryptionContext:";

/// The condition key naming the KEYS of the request's encryption context, one value per
/// entry: "kms:EncryptionContextKeys … compares the encryption context keys in the request
/// with those specified in the policy" (KMS's own condition keys). A multi-valued key, so a
/// statement decides it under one of IAM's set qualifiers.
const ENCRYPTION_CONTEXT_KEYS_KEY: &str = "kms:EncryptionContextKeys";

/// The global condition keys that name the RESOURCE a request was made ON BEHALF OF, and
/// the account holding it: "aws:SourceArn — the ARN of the resource that is making a
/// service-to-service request" and "aws:SourceAccount — the account the resource making a
/// service-to-service request belongs to" (IAM's global condition keys). Only a request
/// another AWS service makes as its own service principal for one of its resources has a
/// value for either, and a key policy written for such a caller is scoped by them.
const SOURCE_ARN_KEY: &str = "aws:SourceArn";
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// KMS's own name for the account a request came from: "kms:CallerAccount … compares the
/// Amazon Web Services account of the caller with the account specified in the policy" (KMS's
/// own condition keys). Every request a principal of an account makes has a value for it,
/// which is why a policy that confines a key to one service's use of it FOR ONE ACCOUNT — the
/// default policy of a key AWS manages ([`super::aws_managed_key_policy`]) — scopes its grant
/// by this key beside [`VIA_SERVICE_KEY`].
const CALLER_ACCOUNT_KEY: &str = "kms:CallerAccount";

/// The global condition key naming the TRANSPORT a request arrived over:
/// "aws:SecureTransport — whether the request was sent using SSL" (IAM's global condition
/// keys). Every request this gate judges answers [`SECURE_TRANSPORT_VALUE`] for it, which is
/// the one value it DECIDES rather than guesses: this service's API is reached over TLS, and
/// so is this emulator's own endpoint. Answering for it is what lets a statement scoped to
/// the transport — the "deny every call that is not over TLS" statement key policies carry —
/// be decided for the request at hand instead of staying undecided and read fail-closed.
const SECURE_TRANSPORT_KEY: &str = "aws:SecureTransport";

/// The value every request answers [`SECURE_TRANSPORT_KEY`] with, in the spelling the policy
/// language gives a boolean condition value.
const SECURE_TRANSPORT_VALUE: &str = "true";

/// The condition key naming the service a request was made THROUGH: "kms:ViaService …
/// limits use of a KMS key to requests from particular Amazon Web Services services" (KMS's
/// own condition keys). Its value is that service's regional endpoint name, and only a
/// request another service makes on a caller's behalf has one.
const VIA_SERVICE_KEY: &str = "kms:ViaService";

/// The most entries of a request's encryption context this gate copies out of the request
/// to decide a condition over.
///
/// A policy scopes a key to a handful of named entries, so this is far above what a
/// statement is written against; it is here so that what one request makes this gate hold
/// and scan is bounded by a constant rather than by a count the caller chooses. A request
/// carrying more entries than this is judged with NO encryption-context key answered for,
/// so a statement conditioned on one stays undecided and is read fail-closed.
pub const MAX_PUBLISHED_ENCRYPTION_CONTEXT_ENTRIES: usize = 64;

/// The principal a request speaks for, with everything a decision about it is made from.
#[derive(Debug, Clone)]
pub struct Caller {
    /// The principal's ARN, as `sts:GetCallerIdentity` reports it — what a refusal names.
    pub arn: String,
    /// The IAM identity whose identity-based documents are in force on this caller: the
    /// principal itself for a long-term credential, and the ROLE for a session of one, whose
    /// policies such a credential carries ([`Caller::read_policies_of`]).
    ///
    /// It is the identity a RECORD of a decision about this caller names, beside the
    /// principal the refusal blames ([`pointer_at_the_detail`]) — the two differ for every
    /// session, which is why both are carried.
    pub identity_arn: String,
    /// The spellings a policy statement names this principal ITSELF by: the session ARN
    /// STS reports, and the ARN of the IAM role behind an assumed-role session. A
    /// statement naming one of these grants to the caller outright.
    pub principals: Vec<String>,
    /// The spellings a statement names the caller's whole ACCOUNT by — see the module
    /// docs for what naming the account does and does not grant.
    pub account: Vec<String>,
    /// The identity-based policy documents in force on the principal.
    pub documents: Vec<String>,
    /// What the CREDENTIAL ITSELF was scoped to: the session policies its mint passed, as
    /// they read at the instant of this request ([`sts_store::session_scoping_documents`]).
    ///
    /// They SCOPE the permissions of the identity down and grant nothing of their own: "the
    /// resulting session's permissions are the intersection of the role's identity-based
    /// policies and the session policies" (`AssumeRoleRequest$Policy`, the token service's
    /// model), so a use of a key the scope does not allow is refused even where the key's
    /// policy and the identity's own documents allow it — and the refusal names the scope as
    /// what withheld the grant, because that is the document a caller would have to change.
    /// A long-term access key, and a session no mint scoped, is capped by nothing
    /// ([`sts_store::ScopingPolicies::caps_nothing`]).
    pub scope: sts_store::ScopingPolicies,
    /// Set when this request presents the account's own published credential.
    pub account_credential: bool,
    /// Set when the principal has a policy attached whose document the IAM store does
    /// not hold — an AWS-managed policy (see the module docs).
    pub unreadable_attachment: bool,
    /// Set for a request another AWS SERVICE made as its own service principal on behalf of
    /// one of its resources ([`Caller::service_principal`]): the resource that request was
    /// made for. `None` for a request a caller made with a credential of its own, which has
    /// no value for [`SOURCE_ARN_KEY`] at all.
    pub on_behalf_of: Option<CallingResource>,
    /// The regional endpoint name of the service a request arrived THROUGH, for one another
    /// service made on this caller's behalf while serving a call of its own — the value of
    /// [`VIA_SERVICE_KEY`]. `None` for a request the caller made to this service DIRECTLY,
    /// which has no value for that key at all.
    pub via_service: Option<String>,
    /// Set for a request that reached this service on the IN-PROCESS path another emulated
    /// service calls it over, rather than from a socket a client opened.
    ///
    /// It is what answers for the via-service value of a key AWS MANAGES: such a key exists
    /// because one service needs one and its policy confines it to that service's path to it
    /// ([`super::aws_managed_key_policy`]), and the in-process callback is the only path such
    /// a call can arrive on here. The signal is the framework's
    /// [`::smithy_server_runtime::CallbackRecursionDepth`] request extension, which never
    /// travels over the wire: nothing a client can send, on any socket and signed with any
    /// credential, sets it. What it cannot say is WHICH service called, so the value is read
    /// off the key's own predefined alias rather than off the request.
    pub in_process: bool,
    /// The id of the organization the calling account belongs to, as AWS Organizations holds
    /// it, `None` while it belongs to none — and `None` too for a decision taken without
    /// reaching that store, which then answers for neither organization key (see
    /// [`request_conditions`]).
    pub organization: Option<String>,
    /// Whether the two organization condition keys are ANSWERED for this caller — whether the
    /// decision knows which organization applies, even when the answer is "none".
    ///
    /// Set for every caller whose membership this gate read, and for the callers no
    /// organization applies to at all (a service principal, which "aws:PrincipalOrgID … does
    /// not apply to"); clear only for a decision taken through an already-locked IAM store,
    /// which never reached AWS Organizations' own store, so a clause over either key stays
    /// undecided there rather than being decided as absent.
    pub organization_is_known: bool,
}

/// The resource a service-to-service request was made ON BEHALF OF, as the condition keys
/// a grant to a service principal is scoped by name it.
#[derive(Debug, Clone)]
pub struct CallingResource {
    /// The resource's ARN — the value of [`SOURCE_ARN_KEY`].
    pub arn: String,
    /// The account holding it — the value of [`SOURCE_ACCOUNT_KEY`], empty for an ARN that
    /// names no account, which declares no value for that key rather than a guess.
    pub account: String,
}

impl Caller {
    /// The caller of a request an AWS SERVICE made as its own service principal on behalf of
    /// one of its own resources — the shape of a cryptographic operation CloudFront performs
    /// for an origin fetch its origin access control signed, which arrives as the
    /// `cloudfront.amazonaws.com` principal with `aws:SourceArn` naming the distribution.
    ///
    /// Such a caller is NOT a principal of the account: it holds no identity-based policies
    /// (there is no IAM entity to attach one to), and naming the account grants it nothing,
    /// so the KEY's own policy is the only document in force over it — which is why a key
    /// whose policy does not name the service principal refuses it even when the account's
    /// own credential would be served. What it carries instead is the resource it acts for,
    /// which is what a grant to that principal is scoped by ([`CallingResource`]).
    #[must_use]
    pub fn service_principal(principal: &str, source_arn: &str) -> Self {
        let account = ::service_common::arn::parse(source_arn)
            .map(|arn| arn.account.to_string())
            .unwrap_or_default();
        Self {
            arn: principal.to_string(),
            // A service principal is no IAM entity, so the identity whose documents are in
            // force is the principal itself, and it carries none.
            identity_arn: principal.to_string(),
            principals: vec![principal.to_string()],
            account: Vec::new(),
            documents: Vec::new(),
            // The credential a service signs such a call with is one the emulator minted for
            // that one call and no mint scoped it, so nothing caps it beyond the key's own
            // policy.
            scope: sts_store::ScopingPolicies::default(),
            account_credential: false,
            unreadable_attachment: false,
            on_behalf_of: Some(CallingResource {
                arn: source_arn.to_string(),
                account,
            }),
            // A call a service makes as its OWN principal is not one it makes on a caller's
            // behalf, which is what the via-service key is about.
            via_service: None,
            in_process: false,
            // "aws:PrincipalOrgID … does not apply to service principals" (IAM's global
            // condition keys): a service principal belongs to no organization, so both keys
            // are answered for such a call and both carry no value.
            organization: None,
            organization_is_known: true,
        }
    }

    /// Whether `grant` was issued to THIS caller, so the permissions it carries are the
    /// caller's: "the identity that gets the permissions in the grant" is the grantee, and
    /// a session of a role is the role it is a session of.
    ///
    /// The grantee is read the ONE way every reader of a grant reads it
    /// ([`super::Grant::grantee_identity`]), so a grant issued to a SERVICE principal is held
    /// by the service making a call as that principal exactly as a grant issued to an IAM
    /// identity is held by that identity.
    #[must_use]
    pub fn holds(&self, grant: &super::Grant) -> bool {
        grant.grantee_identity().is_some_and(|grantee| {
            self.principals
                .iter()
                .any(|principal| principal == grantee)
        })
    }

    /// Whether `grant` NOMINATES this caller as a principal that may retire it: "permission
    /// to retire a grant is determined primarily by the grant"
    /// (`smithy_query(query="doc",shape="RetireGrant")`), and the retiring principal is the
    /// identity a grant names for exactly that, so it needs no policy and no permission of
    /// its own. A session of a role is the role it is a session of, the same reading
    /// [`Self::holds`] makes of a grantee.
    #[must_use]
    pub fn retires(&self, grant: &super::Grant) -> bool {
        grant.retiring_identity().is_some_and(|retiring| {
            self.principals
                .iter()
                .any(|principal| principal == retiring)
        })
    }

    /// What this caller is asking of a key: `operation`, as it ARRIVED — through the service
    /// a request made on this caller's behalf came through ([`Self::via_service`]), and
    /// directly for every other request.
    #[must_use]
    fn asking<'a>(&'a self, operation: &'a str) -> RequestedUse<'a> {
        match self.via_service.as_deref() {
            Some(via_service) => RequestedUse::through_service(operation, via_service),
            None => RequestedUse::direct(operation),
        }
    }

    /// Whether this caller's identity-based half of the decision cannot refuse: the
    /// account's own credential, or a principal carrying a grant this emulator cannot
    /// read (see the module docs).
    fn identity_is_unbounded(&self) -> bool {
        self.account_credential || self.unreadable_attachment
    }

    /// Read what the IAM identity `identity_arn` names may do, through the IAM service's
    /// OWN accessor: the documents in force on it — its inline policies and the default
    /// version of each managed policy attached to it, whether that policy belongs to this
    /// account or to AWS — and whether it carries an attachment whose document the store
    /// holds none for.
    ///
    /// The collection rule itself lives in IAM
    /// ([`iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State::principal_policies`]),
    /// so this service sees exactly what `PutRolePolicy`/`AttachRolePolicy` put in force
    /// and reads a principal's permissions as IAM's own authorizer reads them. Only a
    /// policy the store resolves NO document for leaves part of the principal's authority
    /// unknown, which is what [`Self::unreadable_attachment`] stands for.
    fn read_policies_of(
        &mut self,
        store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
        identity_arn: &str,
    ) {
        self.identity_arn = identity_arn.to_string();
        if let Some(policies) = store.principal_policies(identity_arn) {
            self.documents = policies.documents;
            self.unreadable_attachment = !policies.uncarried.is_empty();
        }
    }
}

/// Whether the authorities in force let `caller` perform `kms:<operation>` on `key`, and
/// the refusal message when they do not.
///
/// `presented` is `Some` of the grants the request's own grant tokens name — the handler
/// resolves them out of the store
/// ([`super::ComAmazonawsKmsTrentserviceState::grants_for_tokens`]) — and `None` for a
/// request that presents no grant token at all. Those grants ADD
/// to the permission in force: they are judged beside the key's own policy, the caller's
/// identity-based policies and the grants issued to the caller, so a token naming a grant
/// that does not cover this request leaves it exactly where a request carrying no token
/// stands, and a request whose tokens name NO grant this endpoint holds presents an EMPTY
/// set and is judged the same way. A grant token carries no permission away: nothing about
/// presenting one can refuse a request the remaining authorities allow.
///
/// `context` is the request's encryption context, which a grant's
/// `EncryptionContextEquals` / `EncryptionContextSubset` constraint is judged against, which
/// the `kms:` condition keys of a conditioned policy statement are decided against, and
/// which an operation that takes none passes as `None`.
///
/// How the request ARRIVED is the caller's own ([`Caller::via_service`]): a request another
/// service made on this caller's behalf is decided with the value that service's path to the
/// key carries, and one the caller made to this service directly with no value for it at all.
/// [`authorize_use`] is this decision with that arrival stated by the asker instead, for a
/// service that judges a use of a key itself rather than calling this one.
pub fn authorize(
    caller: &Caller,
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &super::Cmk,
    operation: &str,
    context: Option<&HashMap<String, String>>,
    presented: Option<&[&super::Grant]>,
) -> Result<(), String> {
    authorize_use(
        caller,
        state,
        region,
        key,
        caller.asking(operation),
        context,
        presented,
    )
}

/// What a request asks of a key: the KMS operation, and the AWS service the request
/// arrived THROUGH, for one another service performs on the caller's behalf.
#[derive(Debug, Clone, Copy)]
pub struct RequestedUse<'a> {
    /// The KMS operation, without this service's `kms:` namespace.
    operation: &'a str,
    /// The regional endpoint name of the service the request arrived through, which is
    /// the value of [`VIA_SERVICE_KEY`]; `None` for a request made to this service
    /// directly, which has no value for that key.
    via_service: Option<&'a str>,
}

impl<'a> RequestedUse<'a> {
    /// `operation`, as a caller asked it of this service directly.
    #[must_use]
    pub fn direct(operation: &'a str) -> Self {
        Self {
            operation,
            via_service: None,
        }
    }

    /// `operation`, as another service performs it on the caller's behalf. `via_service`
    /// is that service's regional endpoint name.
    #[must_use]
    pub fn through_service(operation: &'a str, via_service: &'a str) -> Self {
        Self {
            operation,
            via_service: Some(via_service),
        }
    }
}

/// The regional endpoint name a request on the IN-PROCESS path reached `key` through, for a
/// key AWS MANAGES — the value of [`VIA_SERVICE_KEY`] for that request; `None` for every
/// other key and every request from a socket.
///
/// A key AWS manages exists because one service needs one, and its policy confines every
/// cryptographic use of it to that service's path to the key
/// ([`super::aws_managed_key_policy`]). The only path such a call can take here is the
/// in-process callback ([`Caller::in_process`]), which says that a service is calling but not
/// which one — so the endpoint is read off the key's own predefined alias, exactly as the
/// key's policy was written from it, and a key no predefined alias names answers for nothing.
fn owning_service_path(
    caller: &Caller,
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &super::Cmk,
) -> Option<String> {
    if !caller.in_process || key.key_manager != super::KEY_MANAGER_AWS {
        return None;
    }
    state
        .aliases_in(region)
        .into_iter()
        .find(|alias| {
            alias.target_key_id == key.key_id && super::is_predefined_aws_alias(&alias.alias_name)
        })
        .and_then(|alias| super::aws_managed_key_via_service(&alias.alias_name, region))
}

/// [`authorize`] for a use of the key that a request may have reached THROUGH another AWS
/// service, which performs the cryptographic operation on the caller's behalf.
///
/// A statement scoped by `kms:ViaService` governs exactly the requests that arrive through
/// the service it names, so the decision is made with the value
/// [`RequestedUse::through_service`] carries; a request made to this service directly has
/// no value for that key and is the whole of [`authorize`].
pub fn authorize_use(
    caller: &Caller,
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &super::Cmk,
    requested: RequestedUse<'_>,
    context: Option<&HashMap<String, String>>,
    presented: Option<&[&super::Grant]>,
) -> Result<(), String> {
    match refused_use(caller, state, region, key, requested, context, presented) {
        Some(withheld) => Err(withheld.message),
        None => Ok(()),
    }
}

/// [`authorize_use`] with the DECISION it reached carried whole rather than its sentence
/// alone, for an asker that has to say the decision a second time — in the pointer at the
/// record of it ([`pointer_at_the_detail`]).
///
/// `None` for a use the authorities in force permit, and `Some` of what withheld it
/// otherwise: the same answer [`authorize_use`] gives, which is this with everything but the
/// sentence dropped.
#[must_use]
pub fn refused_use(
    caller: &Caller,
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &super::Cmk,
    requested: RequestedUse<'_>,
    context: Option<&HashMap<String, String>>,
    presented: Option<&[&super::Grant]>,
) -> Option<WithheldUse> {
    decide(
        caller,
        state,
        region,
        key,
        requested,
        context,
        GrantAuthority::OfTheRequest(presented),
    )
    .err()
}

/// [`authorize`] for an operation whose GRANT-based authority is ONE named grant, which the
/// asker judges itself — so this is the decision over the remaining authorities alone: the
/// key's own policy, the caller's identity-based policies and the account's delegation.
///
/// `RetireGrant` is that operation. "Permission to retire a grant is determined primarily
/// by the grant" (`smithy_query(query="doc",shape="RetireGrant")`) and the grant that
/// carries that permission is THE grant being retired — "by the grantee principal if the
/// grant allows the RetireGrant operation" — so another grant on the same key carries no
/// permission over it, however many operations that other grant lists. Every other
/// operation draws on every grant the caller holds on the key, which is what [`authorize`]
/// decides.
pub fn authorize_by_policy(
    caller: &Caller,
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &super::Cmk,
    operation: &str,
) -> Result<(), String> {
    decide(
        caller,
        state,
        region,
        key,
        caller.asking(operation),
        None,
        GrantAuthority::None,
    )
    .map_err(|withheld| withheld.message)
}

/// What a decision that WITHHELD a use of a key knows about it: the sentence AWS words the
/// refusal in, and the facts the decision was reached from.
///
/// The sentence is the whole of what a caller refused by [`authorize_use`] is told. The rest
/// is what a record of the decision is filed from ([`pointer_at_the_detail`]), so a service
/// that relays this refusal as the answer a KMS client sees can point the caller at that
/// record instead of restating the decision.
#[derive(Debug, Clone)]
pub struct WithheldUse {
    /// AWS's own sentence for this refusal: who was refused, which action, on which key, and
    /// which of the documents in force withheld it.
    pub message: String,
    /// The IAM action the decision was taken on, fully qualified (`kms:<operation>`).
    pub action: String,
    /// The ARN of the key the decision was taken against.
    pub resource: String,
    /// The condition context the decision was taken in, as this gate assembled it from the
    /// request ([`request_conditions`]).
    pub context: Vec<(String, String)>,
    /// Whether a statement ABOUT this request said `Deny`, as against nothing in force
    /// allowing it.
    pub explicit_deny: bool,
}

/// Which GRANTS a decision may draw permission from.
enum GrantAuthority<'a> {
    /// The grants in force for the REQUEST: every grant on the key issued to the caller,
    /// plus the ones its own grant tokens name (`None` for a request that presents no
    /// token), each an additional source of permission.
    OfTheRequest(Option<&'a [&'a super::Grant]>),
    /// None at all: the asker judged the one grant its operation is about
    /// ([`authorize_by_policy`]).
    None,
}

/// The one decision [`authorize_use`] and [`authorize_by_policy`] both are, with `grants`
/// saying which grants it may draw permission from.
fn decide(
    caller: &Caller,
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &super::Cmk,
    requested: RequestedUse<'_>,
    context: Option<&HashMap<String, String>>,
    grants: GrantAuthority<'_>,
) -> Result<(), WithheldUse> {
    let RequestedUse {
        operation,
        via_service,
    } = requested;
    let action = format!("{}:{operation}", super::ARN_SERVICE);

    // A key AWS MANAGES is confined by its own policy to the path of the service it belongs
    // to ([`super::aws_managed_key_policy`]), and in this emulator that service reaches the
    // key over the in-process callback — so for such a key a request arriving on that path
    // answers for the via-service value the key's own alias names. A request that already
    // states how it arrived keeps what it stated.
    let owning_service = owning_service_path(caller, state, region, key);
    let via_service = via_service.or(owning_service.as_deref());

    // The condition keys this request answers for: the values it carries, and the names it
    // DECLARES it models. Without them a statement scoped by a condition could not be
    // decided at all, and the evaluator's fail-closed reading would apply a `Deny` to
    // requests it does not cover — which is what a conditioned statement is written to
    // exclude.
    let conditions = request_conditions(caller, context, via_service);
    let request_context = conditions.carried.as_slice();
    let published = conditions.published.as_slice();

    // What every refusal below carries beside its sentence: the action and the key the
    // decision was taken on, the context it was taken in, and whether a statement about the
    // request denied it ([`WithheldUse`]).
    let withheld = |message: String, explicit_deny: bool| WithheldUse {
        message,
        action: action.clone(),
        resource: key.arn.clone(),
        context: conditions.carried.clone(),
        explicit_deny,
    };

    // An explicit `Deny` wins over every grant, whichever document states it, and
    // denying the ACCOUNT denies each of its principals — so the deny is decided against
    // the caller's own spellings and its account's together.
    let mut denying = caller.principals.clone();
    denying.extend_from_slice(&caller.account);
    let deny_request = iam::Request::new(&action, &key.arn, &denying)
        .with_context(request_context)
        .with_published_keys(published);
    if iam::resource_decision(&key.policy, &deny_request) == Decision::Denied {
        return Err(withheld(
            explicit_deny_message(
                &caller.arn,
                &action,
                &key.arn,
                iam::RESOURCE_POLICY_EXPLICIT_DENY,
            ),
            true,
        ));
    }
    let granting = iam::Request::new(&action, &key.arn, &caller.principals)
        .with_context(request_context)
        .with_published_keys(published);
    let identity_said = iam::identity_decision(&caller.documents, &granting);
    if identity_said == Decision::Denied {
        return Err(withheld(
            explicit_deny_message(
                &caller.arn,
                &action,
                &key.arn,
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            ),
            true,
        ));
    }
    // What the SCOPE the credential was minted with leaves of whatever the authorities below
    // grant ([`Caller::scope`]): a `Deny` in it refuses the request outright, exactly as one
    // in either policy does, and a scope that does not ALLOW the request withholds it however
    // wide those authorities are — which is what [`within_scope`] answers once one of them
    // has granted it.
    let scoped = caller.scope.decision(&granting);
    if scoped == Decision::Denied {
        return Err(withheld(
            explicit_deny_message(
                &caller.arn,
                &action,
                &key.arn,
                iam::SESSION_POLICY_EXPLICIT_DENY,
            ),
            true,
        ));
    }
    let within_scope = || match scoped {
        Decision::Allowed => Ok(()),
        _ => Err(withheld(
            no_session_policy_message(&caller.arn, &action, &key.arn),
            false,
        )),
    };

    // WHICH document has to change is what AWS's two implicit-deny sentences say, and the
    // key policy decides which one applies: a policy that does not allow the action for
    // this caller or its account withholds it outright, and no identity policy can widen a
    // key policy that grants nothing — while a policy that DELEGATES to the account leaves
    // the principal's own identity policies as the permission it is missing. The key
    // policy delegates only when the statement that allows the account APPLIES to this
    // request, so a delegation gated on a condition the request does not satisfy is no
    // delegation and the key policy is the document that withheld the action.
    let delegates_to_account = || {
        !caller.account.is_empty()
            && iam::resource_decision(
                &key.policy,
                &iam::Request::new(&action, &key.arn, &caller.account)
                    .with_context(request_context)
                    .with_published_keys(published),
            ) == Decision::Allowed
    };
    let no_allow_message = |delegates: bool| {
        if delegates {
            no_identity_policy_message(&caller.arn, &action, &key.arn)
        } else {
            no_resource_policy_message(&caller.arn, &action, &key.arn)
        }
    };

    // A grant permits exactly the operations it lists, on the one key it covers, under
    // its own encryption-context constraints. Two sets of grants are in force at once: the
    // ones the request's own tokens name, and the ones ISSUED to the caller — "the grantee
    // principal" holds a grant's permissions without presenting anything, which is why
    // `RetireGrant` and `RevokeGrant` withdraw its access.
    //
    // "Use a grant token when your permission to call this operation comes from a new grant
    // that has not yet achieved eventual consistency"
    // (`smithy_query(query="doc",shape="CreateGrantResponse",member="GrantToken")`) makes a
    // presented token an ADDITIONAL source of permission: it is consulted beside everything
    // else in force, so a token naming a grant that does not cover this request — and a
    // token naming no grant this endpoint holds at all, which presents an EMPTY set — takes
    // none of the permission already in force away, and the decision carries on to the
    // caller's own grants and the two policies.
    match grants {
        GrantAuthority::OfTheRequest(presented) => {
            // The resource this request was made ON BEHALF OF, which is what a grant's
            // `SourceArn` constraint narrows it to ([`super::Grant::covers_resource`]).
            let made_for = caller
                .on_behalf_of
                .as_ref()
                .map(|source| source.arn.as_str());
            let by_presented_grant = presented.unwrap_or_default().iter().any(|grant| {
                grant.permits(&key.key_id, operation, context) && grant.covers_resource(made_for)
            });
            if by_presented_grant {
                return within_scope();
            }
            let by_grant = state
                .grants_for_key(region, &key.key_id)
                .into_iter()
                .any(|grant| {
                    caller.holds(grant)
                        && grant.permits(&key.key_id, operation, context)
                        && grant.covers_resource(made_for)
                });
            if by_grant {
                return within_scope();
            }
        }
        // The asker judged the one grant its operation is about, so no grant is consulted
        // here (see [`authorize_by_policy`]).
        GrantAuthority::None => {}
    }

    // A key-policy statement naming the principal itself grants outright; one naming the
    // account delegates to that account's identity policies (see the module docs). Either way
    // the grant stands only as far as the credential's own scope leaves it.
    if iam::resource_decision(&key.policy, &granting) == Decision::Allowed {
        return within_scope();
    }
    let delegates = delegates_to_account();
    if delegates && (caller.identity_is_unbounded() || identity_said == Decision::Allowed) {
        return within_scope();
    }
    Err(withheld(no_allow_message(delegates), false))
}

/// File the AUTHORIZATION DETAIL of a refusal this gate decided, and answer the clause a
/// refusal that publishes one CLOSES with: the console address that detail can be read at,
/// and the API to read it from, naming the authorization id it is filed under.
///
/// "Supported services include an authorization ID in the access denied error message. Pass
/// that ID to this operation to retrieve the details" (`GetRequestAuthorizationDetails`), so
/// the id is how a caller gets from a refusal to WHICH statement withheld the call, and this
/// clause is how the refusal hands it over.
///
/// Nothing of the record or of the clause is this service's own: the record is filed through
/// the identity service's own seam, into the store the service that SERVES that read owns —
/// so the id handed out resolves through the operation the message names, and no second copy
/// of it exists — and the clause is the tree's one wording of such a pointer
/// ([`::service_common::iam_authorization::authorization_details_pointer`]).
///
/// `console_region` is the Region whose console shows the detail: this endpoint is regional,
/// and a call to it is decided in the Region it was addressed in.
///
/// `None` where the identity service's store cannot be reached at all: no detail then exists
/// for a caller to read, so such a refusal hands out no id for one.
///
/// LOCKING: this takes the identity service's store. Call it with no store of this service
/// held.
#[must_use]
pub fn pointer_at_the_detail<Eng: Send + Sync + 'static>(
    engine: &Eng,
    console_region: &str,
    caller: &Caller,
    withheld: &WithheldUse,
) -> Option<String> {
    let store = iam_store::service_state(engine)?;
    let authorization_id = {
        let store = store.lock();
        iam_store::authorization::details::record_denial(
            &store,
            &iam_store::authorization::details::DecidedRequest {
                principal: &caller.arn,
                identity: &caller.identity_arn,
                action: &withheld.action,
                resource: &withheld.resource,
                context: &withheld.context,
                explicit_deny: withheld.explicit_deny,
                // This gate reads no permissions boundary: what caps a use of a key beside
                // the documents in force is the SCOPE the credential was minted with
                // ([`Caller::scope`]), which is reported below.
                boundary: None,
                session_policies: caller.scope.documents.len(),
            },
        )
    };
    Some(
        ::service_common::iam_authorization::authorization_details_pointer(
            console_region,
            &authorization_id,
        ),
    )
}

/// Whether a key policy document the request is attaching to the key `key_arn` leaves
/// `caller` a path to a subsequent `kms:PutKeyPolicy` on that key — the POLICY LOCKOUT
/// SAFETY CHECK.
///
/// "The key policy must allow the calling principal to make a subsequent PutKeyPolicy
/// request on the KMS key. This reduces the risk that the KMS key becomes unmanageable"
/// (`smithy_query(query="doc",shape="PutKeyPolicyRequest",member="Policy")`), so the
/// question is the one [`authorize_use`] answers for every other request, asked of the
/// CANDIDATE document and of the one action that can replace it.
///
/// A statement naming the caller ITSELF keeps the path open outright, and one naming the
/// caller's ACCOUNT keeps it open through that account's own identity policies, which the
/// account can still write — the delegation the module docs record, which is why the
/// default key policy passes this check. An explicit `Deny` over the caller or its
/// account closes the path whatever else the document allows, and a conditioned allow
/// this gate cannot decide for a future request leaves no path either.
///
/// Identity-based policies and grants are not consulted: neither can authorize an action
/// on a key whose own policy withholds it, and a grant carries only the cryptographic
/// operations a grant may carry.
#[must_use]
pub fn permits_policy_management(caller: &Caller, policy: &str, key_arn: &str) -> bool {
    let action = format!("{}:{POLICY_MANAGEMENT_OPERATION}", super::ARN_SERVICE);
    let conditions = request_conditions(caller, None, caller.via_service.as_deref());
    let mut principals = caller.principals.clone();
    principals.extend_from_slice(&caller.account);
    let request = iam::Request::new(&action, key_arn, &principals)
        .with_context(&conditions.carried)
        .with_published_keys(&conditions.published);
    iam::resource_decision(policy, &request) == Decision::Allowed
}

/// The operation whose availability the policy-lockout safety check is about: the one
/// that REPLACES a key's policy, so a document that withholds it is a document nothing
/// can replace.
const POLICY_MANAGEMENT_OPERATION: &str = "PutKeyPolicy";

/// Whether the authorities in force let `caller` perform an ACCOUNT-LEVEL
/// `kms:<operation>` — one that names no KMS key — and the refusal message when they do
/// not.
///
/// Such an operation reaches no key, so no key policy is in force and the whole decision
/// is the calling principal's identity-based policies: the permission KMS documents for
/// one of these is an IAM-policy permission
/// (`smithy_query(query="doc",shape="ListAliases")`: "Required permissions:
/// kms:ListAliases (IAM policy)"), and a principal whose identity policies do not allow
/// the action holds no other authority to fall back on — a grant covers one key and a key
/// policy governs one key, so neither can carry a request that is about neither.
///
/// The resource the request is judged against is the whole service in `region`
/// ([`account_resource`]), because an action with no resource type is written in a policy
/// against the service's wildcard ARN.
pub fn authorize_account_action(
    caller: &Caller,
    region: &str,
    operation: &str,
) -> Result<(), String> {
    let action = format!("{}:{operation}", super::ARN_SERVICE);
    let resource = account_resource(region);

    // The same request context every key-scoped decision answers for, so one statement
    // scoped to a principal is read the same way whichever operation asks. An operation
    // that names no key takes no encryption context either, so the request carries no
    // entry of that family.
    let conditions = request_conditions(caller, None, caller.via_service.as_deref());
    let request = iam::Request::new(&action, &resource, &caller.principals)
        .with_context(&conditions.carried)
        .with_published_keys(&conditions.published);

    match iam::identity_decision(&caller.documents, &request) {
        // An explicit `Deny` wins over every `Allow`, whichever of the caller's documents
        // states it.
        Decision::Denied => Err(explicit_deny_message(
            &caller.arn,
            &action,
            &resource,
            iam::IDENTITY_POLICY_EXPLICIT_DENY,
        )),
        Decision::Allowed => within_account_scope(caller, &request, &action, &resource),
        // A caller whose identity-based half cannot refuse (see the module docs) is
        // served: refusing on evidence this emulator does not hold would deny access AWS
        // permits.
        _ if caller.identity_is_unbounded() => {
            within_account_scope(caller, &request, &action, &resource)
        }
        _ => Err(no_identity_policy_message(&caller.arn, &action, &resource)),
    }
}

/// What the SCOPE the credential was minted with leaves of an account-level grant
/// ([`Caller::scope`]): the same cap [`decide`] applies to a use of a key, asked of an
/// operation that names none.
///
/// A session policy grants nothing of its own, so a request it does not allow is refused even
/// where the identity's documents allow it, and the refusal names the scope as the document
/// that withheld the grant — while a credential no mint scoped is capped by nothing and
/// passes.
fn within_account_scope(
    caller: &Caller,
    request: &iam::Request<'_>,
    action: &str,
    resource: &str,
) -> Result<(), String> {
    match caller.scope.decision(request) {
        Decision::Allowed => Ok(()),
        Decision::Denied => Err(explicit_deny_message(
            &caller.arn,
            action,
            resource,
            iam::SESSION_POLICY_EXPLICIT_DENY,
        )),
        Decision::NotStated => Err(no_session_policy_message(&caller.arn, action, resource)),
    }
}

/// Whether the authorities in force let `caller` ADMINISTER `key` — change the key itself
/// rather than use it — and the refusal message when they do not.
///
/// A key whose `KeyManager` is Amazon Web Services ([`super::KEY_MANAGER_AWS`]) is one
/// Amazon Web Services manages rather than one the customer created: "KMS keys in your
/// Amazon Web Services account are either customer managed or Amazon Web Services managed"
/// (`smithy_query(query="doc",shape="KeyMetadata",member="KeyManager")`), and the manager of
/// a key is who administers it. The key policy such a key carries is the owning service's
/// own, written to let that service use the key for the account's resources and to let the
/// account READ the key — so it delegates no administration of the key to the account, and a
/// call from the account that would CHANGE the key is refused for want of permission with
/// the sentence AWS words for an action no resource-based policy allows
/// ([`no_resource_policy_message`]), leaving the key as it was.
///
/// Which calls those are is what the key record holds: a call that writes the key's key
/// state, its key material, its rotation schedule, its key policy, its description, its
/// tags or its multi-Region layout administers it, while reading its metadata and using
/// it in a cryptographic operation do not and are decided by [`authorize_use`] like any
/// other use.
///
/// A key the CUSTOMER manages is administered by the account that created it, so this
/// refuses nothing on one. One function for every operation that administers a key, so no
/// two of them decide the same key differently.
pub fn authorize_key_administration(
    caller: &Caller,
    key: &super::Cmk,
    operation: &str,
) -> Result<(), String> {
    if key.key_manager != super::KEY_MANAGER_AWS {
        return Ok(());
    }
    Err(no_resource_policy_message(
        &caller.arn,
        &format!("{}:{operation}", super::ARN_SERVICE),
        &key.arn,
    ))
}

/// [`authorize_key_administration`] on an operation's own error channel: the
/// `AccessDeniedException` (HTTP 400) that refuses a caller who may not administer the key,
/// which is what AWS answers whatever this service's model declares.
///
/// `caller` is read BEFORE this service's store is locked ([`caller`] reaches other
/// services' stores); `key` is the record the request resolved, so the decision is made
/// about the key the call would change.
pub fn check_key_administration<E>(
    caller: &Caller,
    key: &super::Cmk,
    operation: &str,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    authorize_key_administration(caller, key, operation)
        .map_err(crate::scaffolded::Scaffolded::access_denied)
}

/// The resource an ACCOUNT-LEVEL action is judged against: every KMS resource of this
/// account in `region`, which is what an action carrying no resource type is written
/// against in a policy. Built through [`super::ARN_SERVICE`] and the engine's one ARN
/// builder, the same way [`super::key_arn`] names a key.
#[must_use]
pub fn account_resource(region: &str) -> String {
    ::engine::emulator_arn(super::ARN_SERVICE, region, "*")
}

/// The whole account-level gate an implemented operation needs, on that operation's own
/// error channel: who the request speaks for, whether its identity-based policies allow
/// `kms:<operation>` in the Region the request was signed for, and the
/// `AccessDeniedException` (HTTP 400) that refuses it when they do not.
///
/// One call per handler, so no two account-level operations gate themselves differently —
/// and it reaches no store of this service, so a handler calls it before locking its own.
pub fn check_account_action<E, Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let caller = caller(engine, ctx);
    let region = super::request_region(ctx);
    authorize_account_action(&caller, &region, operation)
        .map_err(crate::scaffolded::Scaffolded::access_denied)
}

/// The condition keys a statement of these documents is judged under: what the request
/// carries a value for, and the names it DECLARES it models.
///
/// A key the request declares is one a clause can be DECIDED over — which is what scopes a
/// conditioned statement to the principals it names and to the encryption contexts it
/// covers — while a clause over any other key stays undecided and is read fail-closed. The
/// declared names are a fixed handful whatever the request carries, so deciding one clause
/// costs the same whatever the caller sent.
#[derive(Debug)]
struct RequestConditions {
    /// The `(key, value)` pairs the request carries, one pair per value.
    carried: Vec<(String, String)>,
    /// The names the request models, each either a key or a whole family.
    published: Vec<&'static str>,
}

/// The condition keys THIS request answers for.
///
/// A caller that speaks for nobody (an expired session credential) carries no principal
/// spelling, so there is nothing to compare and no principal key is declared; the account is
/// read out of the principal's own ARN through the tree's one ARN parse, so an ARN carrying
/// none declares no account key rather than a guess.
///
/// `context` is the request's encryption context, `None` for an operation that takes none.
/// Each entry answers for its own key of the [`ENCRYPTION_CONTEXT_KEY_FAMILY`] and
/// contributes one value of the multi-valued [`ENCRYPTION_CONTEXT_KEYS_KEY`], so a statement
/// conditioned on an entry decides against the values the REQUEST carried — and the family
/// is declared as a whole, so a clause over an entry the request does not carry is decided
/// as absent (IAM: "if the key is not present … a negated condition operator returns true")
/// rather than left undecided.
///
/// Past [`MAX_PUBLISHED_ENCRYPTION_CONTEXT_ENTRIES`] entries none of them is answered for:
/// what this gate copies out of a request is bounded by that constant rather than by a
/// count the caller chooses, and a statement conditioned on an encryption context stays
/// undecided for such a request, which the shared evaluator reads fail-closed.
///
/// `via_service` is the service a request arrived THROUGH, `None` for one made to this
/// service directly: a request that reaches the key through another service carries that
/// service's endpoint name as the value of [`VIA_SERVICE_KEY`], and one made directly
/// carries no value for it at all, so the key is not declared and a clause over it stays
/// undecided rather than being decided as absent.
///
/// [`SECURE_TRANSPORT_KEY`] is answered for by EVERY request, whatever it carries and
/// whichever gate asks: this service's API, and this emulator's own endpoint, are reached
/// over TLS, so the transport is a fact about the request rather than a value the caller
/// states — which is what lets a statement scoped to it be decided here at all.
fn request_conditions(
    caller: &Caller,
    context: Option<&HashMap<String, String>>,
    via_service: Option<&str>,
) -> RequestConditions {
    let mut carried = Vec::new();
    let mut published = Vec::new();
    // Every request judged here arrived over TLS, and so would the subsequent request the
    // policy-lockout safety check asks about, so this one value is answered for whatever else
    // the request carries (see [`SECURE_TRANSPORT_KEY`]).
    carried.push((
        SECURE_TRANSPORT_KEY.to_string(),
        SECURE_TRANSPORT_VALUE.to_string(),
    ));
    published.push(SECURE_TRANSPORT_KEY);
    // A request another service made AS ITS OWN SERVICE PRINCIPAL answers for the resource it
    // was made on behalf of, and for no principal ARN: a service principal is not an IAM
    // entity, so there is no `aws:PrincipalArn` value to compare and a clause over one stays
    // undecided rather than being decided against a service name.
    if let Some(source) = &caller.on_behalf_of {
        carried.push((SOURCE_ARN_KEY.to_string(), source.arn.clone()));
        published.push(SOURCE_ARN_KEY);
        if !source.account.is_empty() {
            carried.push((SOURCE_ACCOUNT_KEY.to_string(), source.account.clone()));
            published.push(SOURCE_ACCOUNT_KEY);
        }
    } else if !caller.principals.is_empty() {
        carried.push((PRINCIPAL_ARN_KEY.to_string(), caller.arn.clone()));
        published.push(PRINCIPAL_ARN_KEY);
        let account = ::service_common::arn::parse(&caller.arn)
            .map(|arn| arn.account)
            .filter(|account| !account.is_empty());
        if let Some(account) = account {
            carried.push((PRINCIPAL_ACCOUNT_KEY.to_string(), account.to_string()));
            published.push(PRINCIPAL_ACCOUNT_KEY);
            // The caller's account is the same fact under KMS's own name for it, which is
            // what a key policy scoping a key to one account names.
            carried.push((CALLER_ACCOUNT_KEY.to_string(), account.to_string()));
            published.push(CALLER_ACCOUNT_KEY);
        }
    }
    let answerable =
        context.is_none_or(|held| held.len() <= MAX_PUBLISHED_ENCRYPTION_CONTEXT_ENTRIES);
    if answerable {
        for (name, value) in context.into_iter().flatten() {
            carried.push((
                format!("{ENCRYPTION_CONTEXT_KEY_FAMILY}{name}"),
                value.clone(),
            ));
            carried.push((ENCRYPTION_CONTEXT_KEYS_KEY.to_string(), name.clone()));
        }
        published.push(ENCRYPTION_CONTEXT_KEY_FAMILY);
        published.push(ENCRYPTION_CONTEXT_KEYS_KEY);
    }
    if let Some(via_service) = via_service {
        carried.push((VIA_SERVICE_KEY.to_string(), via_service.to_string()));
        published.push(VIA_SERVICE_KEY);
    }
    // The ORGANIZATION the calling account belongs to, under the key naming the principal's
    // organization and the one naming the organization of the account that owns the resource:
    // one value, because every resource this service holds belongs to that same account
    // ([`RESOURCE_ORG_ID_KEY`]). Both keys are published for a decision that READ that
    // membership, so an account belonging to no organization carries no value for them and a
    // clause over one is decided from that absence; a decision that never reached the store
    // publishes neither and leaves such a clause undecided.
    if let Some(organization) = &caller.organization {
        carried.push((PRINCIPAL_ORG_ID_KEY.to_string(), organization.clone()));
        carried.push((RESOURCE_ORG_ID_KEY.to_string(), organization.clone()));
    }
    if caller.organization_is_known {
        published.push(PRINCIPAL_ORG_ID_KEY);
        published.push(RESOURCE_ORG_ID_KEY);
    }
    RequestConditions { carried, published }
}

/// How AWS words an authorization failure that no document allowed: who was refused,
/// which action, on which resource, and that no identity-based policy allows the action.
/// Every value in it comes from the request and the caller's credential.
///
/// This is the sentence for a key whose policy DELEGATES the action to the caller's
/// account, where the missing permission is the principal's own; a key policy that allows
/// the action to neither the caller nor its account is withholding it itself and is
/// refused with [`no_resource_policy_message`] instead.
///
/// One function for the whole service, so no two operations word the same refusal
/// differently.
#[must_use]
pub fn no_identity_policy_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// How AWS words an authorization failure the SCOPE the caller's temporary credential was
/// minted with withheld: who was refused, which action, on which resource, and that no
/// session policy allows the action — the sentence for a request the key's own policy and the
/// identity's documents leave to the caller while the session policies its mint passed do not
/// ([`Caller::scope`]).
///
/// Both halves are the tree's own spellings ([`iam::not_authorized_to_perform`] and
/// [`iam::no_session_policy_allows`]), so this service cannot drift from the other services
/// that answer the same refusal class for the same credential.
#[must_use]
pub fn no_session_policy_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "{} {}",
        iam::not_authorized_to_perform(principal, action, resource),
        iam::no_session_policy_allows(action)
    )
}

/// How AWS words an authorization failure the RESOURCE's own policy withheld: who was
/// refused, which action, on which resource, and that no resource-based policy allows the
/// action — the sentence for a key whose policy does not allow the action for this caller
/// or for its account at all, which is the document that has to change.
///
/// The sentence itself is the tree's one spelling of it
/// ([`iam::not_authorized_by_resource_policy`]), so this service cannot drift from the
/// other services that answer the same refusal class; this wrapper keeps the key's ARN and
/// the `kms:` action the only things a caller here has to supply.
#[must_use]
pub fn no_resource_policy_message(principal: &str, action: &str, resource: &str) -> String {
    iam::not_authorized_by_resource_policy(principal, action, resource)
}

/// How AWS words an authorization failure a document explicitly denied, naming which kind
/// of document denied it.
///
/// The sentence ENDS on the clause naming that document, with NOTHING after it: the refusal
/// is a clause-terminated sentence like every sibling in its family
/// ([`no_identity_policy_message`], [`no_resource_policy_message`],
/// [`no_session_policy_message`]), none of which carries a sentence-terminating stop either.
/// What a refusal may go on with is the clause pointing at the decision's published
/// authorization details
/// ([`::service_common::iam_authorization::authorization_details_pointer`]), and that clause
/// brings the stop it opens with — so the stop belongs to the continuation and never to this
/// sentence, which is why appending one here renders a message no answer of this class
/// carries.
///
/// Both halves are the tree's own spellings: the sentence
/// ([`iam::not_authorized_to_perform`]) and `reason`, the clause naming the document that
/// denied it, which callers state as one of the shared constants
/// ([`iam::RESOURCE_POLICY_EXPLICIT_DENY`], [`iam::IDENTITY_POLICY_EXPLICIT_DENY`],
/// [`iam::SESSION_POLICY_EXPLICIT_DENY`]) — so this service cannot drift from the other
/// services that answer the same refusal class. Which DOCUMENT denied it is the only thing
/// that varies between the authorities, so one sentence words all of them.
#[must_use]
fn explicit_deny_message(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "{} {reason}",
        iam::not_authorized_to_perform(principal, action, resource)
    )
}

/// The principal this request speaks for, the documents in force on it, and how the request
/// ARRIVED.
///
/// A request another emulated service is making on this caller's behalf while serving a call
/// of its own arrives in a FORWARD ACCESS SESSION, which that service records under the
/// access key id it signs the call with
/// ([`::service_common::forward_access_sessions`]) — the one thing about a request a client
/// cannot choose for itself. Such a request carries that service's regional endpoint name as
/// the value of [`VIA_SERVICE_KEY`], and a request a caller made to this service directly
/// carries no value for that key at all. The session says HOW the request arrived and nothing
/// about WHO it speaks for: the principal is resolved from the credential the ORIGINATING
/// request presented, so the same key policy statements and the same identity-based documents
/// bind a caller's own call and the one a service makes for it.
///
/// Called BEFORE this service's own store is locked, so the STS and IAM stores it reads
/// are never reached while this service's state guard is held.
pub fn caller<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> Caller {
    let presented = ::engine::extract_akid(&ctx.parts().headers);
    let forwarded =
        ::service_common::forward_access_sessions::session_of(engine, &presented, SystemTime::now());
    let via_service = forwarded
        .as_ref()
        .map(|session| session.via_service.clone());
    // Which PATH this request arrived on, which is what answers for the via-service value of
    // a key AWS manages (see [`Caller::in_process`]).
    let in_process = ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
        .is_some();
    // The credential whose principal the decision is about: the caller's own, which for a
    // forwarded call is the one its own request was signed with rather than the one the
    // relaying service signed this call with.
    let access_key_id = forwarded.map_or(presented, |session| session.caller_access_key_id);
    let resolved = match sts_store::service_state(engine) {
        Some(sts) => sts_store::resolve_request_caller(
            &mut sts.lock(),
            &access_key_id,
            SystemTime::now(),
            ctx.credential_store(),
            // The identity a key this registry never minted speaks for: the account's own
            // published credential, which the IAM lookup below replaces with the user that
            // holds the key when the account holds one for it.
            sts_store::ambient_identity(),
        )
        .map(Some),
        // No STS store on this engine: the only identity a request can present is the
        // account's own published credential.
        None => Ok(None),
    };
    let resolved = match resolved {
        Ok(resolved) => resolved,
        // The session credential has expired, so it speaks for nobody.
        Err(expired) => {
            return Caller {
                arn: format!("an expired session credential ({})", expired.access_key_id),
                // It speaks for no identity either, so no document of any identity was read
                // for it.
                identity_arn: String::new(),
                principals: Vec::new(),
                account: Vec::new(),
                documents: Vec::new(),
                // It carries no principal spelling and no document, so every action it asks
                // for falls to the implicit deny before any scope could cap one.
                scope: sts_store::ScopingPolicies::default(),
                account_credential: false,
                unreadable_attachment: false,
                on_behalf_of: None,
                via_service,
                in_process,
                // It speaks for no principal at all, so there is no account whose
                // organization either key could name, which this decision knows.
                organization: None,
                organization_is_known: true,
            }
        }
    };

    // WHOSE identity-based documents are in force for this credential, which is not always
    // the principal it speaks for: the ROLE behind an assumed-role session, and the IAM USER
    // whose long-term credentials minted a federated-user session — "the session permissions
    // are the intersection of the IAM user policies and the session policies that you pass"
    // (`GetFederationToken`) — read through the token service's one answer for it
    // (`sts_store::Caller::identity_policies_arn`). So a session the account's own published
    // credential is bounded by no identity-based document exactly as that credential
    // itself is, while the principal a refusal names stays the session's own — and what the
    // MINT scoped that credential to caps the whole of it ([`Caller::scope`]), which is the
    // other half of the same reading and is resolved below, once per request, through the
    // token service's own answer for it. With no registry on this engine the credential names
    // no session, speaks for that same account credential and is scoped by nothing.
    let (identity, account_credential, long_term_key, session_policies) = match &resolved {
        Some(resolved) => (
            resolved.identity.clone(),
            resolved.identity_is_account_credential(),
            // A credential that belongs to no session at all is the one case the IAM lookup
            // below resolves to a user.
            resolved.kind.is_none(),
            resolved.session_policies.clone(),
        ),
        None => (
            sts_store::ambient_identity(),
            true,
            true,
            sts_store::SessionPolicies::default(),
        ),
    };
    let mut caller = Caller {
        account_credential,
        principals: vec![identity.arn.clone()],
        account: iam::account_principals(&identity.arn),
        // The identity whose documents are in force, until the lookups below name the role
        // behind a session or the user behind a long-term key ([`Caller::read_policies_of`]).
        identity_arn: identity.arn.clone(),
        arn: identity.arn,
        documents: Vec::new(),
        // Resolved against no IAM store for now: the inline document a mint passed scopes the
        // credential whether or not a store is there, and a managed session policy's document
        // is read from the store below where there is one.
        scope: sts_store::session_scoping_documents(None, &session_policies),
        unreadable_attachment: false,
        on_behalf_of: None,
        via_service,
        in_process,
        // Which organization this account belongs to is AWS Organizations' answer, read from
        // that service's own store.
        organization: account_organization(engine),
        organization_is_known: true,
    };
    let Some(iam_state) = iam_store::service_state(engine) else {
        return caller;
    };
    let store = iam_state.lock();
    // The scope as the account's own records read it NOW, so a managed session policy edited
    // since the mint caps by what it says at the instant of this request.
    caller.scope = sts_store::session_scoping_documents(Some(&store), &session_policies);
    // A LONG-TERM access key: STS's store holds SESSIONS, so its answer for a key it
    // never minted is the account's ambient identity — but IAM's store maps an access key
    // id to the user that owns it, so a request signed with one speaks for THAT user and
    // is judged on the user's policies rather than served as the account.
    if long_term_key && caller.account_credential {
        if let Some(user) = store
            .access_keys
            .get(&access_key_id)
            .and_then(|record| store.users.get(&record.user_key))
        {
            caller.account_credential = false;
            caller.arn = user.arn.clone();
            caller.principals = vec![user.arn.clone()];
        }
    }
    if let Some(role_name) = assumed_role_name(&caller.arn) {
        // An assumed-role session's permissions are the ROLE's, and the role is addressed
        // by the ARN the account holds it under — which carries its PATH, where the session
        // ARN does not.
        if let Some(held) = store.roles.get(&iam_store::name_key(role_name)) {
            caller.principals.push(held.arn.clone());
            let role_arn = held.arn.clone();
            caller.read_policies_of(&store, &role_arn);
        }
    } else if iam_user_name(&caller.arn).is_some() {
        // An IAM user's permissions are its own, under the ARN it was resolved by.
        let user_arn = caller.arn.clone();
        caller.read_policies_of(&store, &user_arn);
    }
    caller
}

/// The principal an IAM ROLE is, with the documents in force on it: the caller of a
/// request another AWS service makes AS a role one of its own resources names — a state
/// machine's execution role, which is the identity Step Functions uses that state
/// machine's key as.
///
/// Such a caller holds exactly what a session of the role holds: the role's ARN is the
/// spelling a key-policy statement names it by, the role's own identity-based policies
/// are the documents in force on it, and a statement naming the ACCOUNT delegates the
/// decision to those documents — the same two halves [`authorize_use`] weighs for a
/// session. It presents no credential of the account's own, so nothing about it is
/// unbounded: a role the IAM store holds no record for carries no documents, which
/// leaves the key's own policy as the only authority over it.
///
/// Call it BEFORE this service's store is locked: it takes IAM's own.
#[must_use]
pub fn role_caller<Eng: Send + Sync + 'static>(engine: &Eng, role_arn: &str) -> Caller {
    let mut caller = match iam_store::service_state(engine) {
        None => undocumented_role_caller(role_arn),
        Some(iam_state) => {
            let store = iam_state.lock();
            role_caller_in(&store, role_arn)
        }
    };
    // The role belongs to the account this emulator serves, so the organization keys are
    // answered from AWS Organizations' own store — read once the IAM guard above is gone, so
    // this takes that store's lock and no other.
    caller.organization = account_organization(engine);
    caller.organization_is_known = true;
    caller
}

/// [`role_caller`] over an IAM store the asking service has ALREADY locked, for a service
/// that reaches IAM through a store handle rather than through the engine.
///
/// The same caller either way — the role's ARN as the spelling a statement names it by and
/// the role's own identity-based documents read through IAM's own accessor — so the two
/// ways in cannot read one role differently.
#[must_use]
pub fn role_caller_in(
    store: &iam_store::ComAmazonawsIamAwsidentitymanagementv20100508State,
    role_arn: &str,
) -> Caller {
    let mut caller = undocumented_role_caller(role_arn);
    caller.read_policies_of(store, role_arn);
    caller
}

/// The role caller with NO document read for it yet: what a role whose documents cannot be
/// reached at all carries, which leaves the key's own policy as the only authority over it.
fn undocumented_role_caller(role_arn: &str) -> Caller {
    Caller {
        arn: role_arn.to_string(),
        // The role IS the identity whose documents are in force on such a caller.
        identity_arn: role_arn.to_string(),
        principals: vec![role_arn.to_string()],
        account: iam::account_principals(role_arn),
        documents: Vec::new(),
        // A role another service uses a key as presents no session credential, so no mint's
        // scope caps what it may do.
        scope: sts_store::ScopingPolicies::default(),
        account_credential: false,
        unreadable_attachment: false,
        on_behalf_of: None,
        // A role another service uses a key AS is the identity of a request that service
        // makes, not one arriving through a service on somebody else's behalf.
        via_service: None,
        // Nothing is known about the path such a request arrived on: the asking service
        // names the role it uses the key as, not a call of its own.
        in_process: false,
        // A decision reached through an already-locked IAM store has not read AWS
        // Organizations' own store, so it answers for neither organization key; the entry
        // point that holds the engine fills this in ([`role_caller`]).
        organization: None,
        organization_is_known: false,
    }
}

/// The id of the organization the account this emulator serves belongs to, or `None` while it
/// belongs to none: the ONE read behind both organization condition keys this gate answers, so
/// the principal's and the resource's sides of a perimeter comparison cannot disagree.
///
/// Which organization that is belongs to AWS Organizations, so it is read from that service's
/// own store — the same answer `organizations:DescribeOrganization` gives, and the same
/// reading of "is this account in an organization, and which one"
/// ([`organizations_store::ComAmazonawsOrganizationsAwsorganizationsv20161128State::caller_organization`]).
///
/// LOCKING: this takes that store's lock and no other.
fn account_organization<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<String> {
    let store = organizations_store::service_state(engine)?;
    let held = store.lock();
    held.caller_organization()
        .map(|organization| organization.id.clone())
}

/// Whether this account really holds the identity `principal` names.
///
/// [`super::names_a_principal_arn`] reads the FORM an identity ARN is written in; this
/// reads whether an identity of that form is there, which is the other half of the
/// question a member documented as "any principal in your Amazon Web Services account"
/// (`smithy_query(query="doc",shape="ListRetirableGrantsRequest",member="RetiringPrincipal")`)
/// asks — and the half that separates a mistyped role name from a principal that holds
/// nothing.
///
/// IAM's own store is the authority for the LONG-LIVED identities of an account (the
/// account itself, its users, its roles), so they are resolved through that store's own
/// accessor rather than from a second record of them kept here. A TEMPORARY identity STS
/// mints exists for as long as its credential does and is no record IAM holds, so an
/// assumed-role session is resolved through the ROLE whose session it is, and a federated
/// user — which `sts:GetFederationToken` names rather than creates — through its form
/// alone.
///
/// An identity of another partition or another account is not one THIS account holds. With
/// no IAM store on this engine there is nothing to resolve against, and nothing is refused
/// on evidence this emulator does not have.
///
/// Call it BEFORE this service's store is locked: it takes IAM's own.
#[must_use]
pub fn account_holds_principal<Eng: Send + Sync + 'static>(engine: &Eng, principal: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse(principal) else {
        return false;
    };
    if arn.partition != ::service_common::iam_policy_principals::ACCOUNT_PARTITION
        || arn.account != ::engine::emulator_account_id()
    {
        return false;
    }
    let Some(iam_state) = iam_store::service_state(engine) else {
        return true;
    };
    let store = iam_state.lock();
    match arn.vendor {
        "iam" => {
            if arn.resource == IAM_ACCOUNT_ROOT_RESOURCE {
                return true;
            }
            if let Some(name) = identity_name(arn.resource, "user") {
                return store.users.contains_key(&iam_store::name_key(name));
            }
            identity_name(arn.resource, "role")
                .is_some_and(|name| store.roles.contains_key(&iam_store::name_key(name)))
        }
        "sts" => {
            if let Some(role_name) = assumed_role_name(principal) {
                return store.roles.contains_key(&iam_store::name_key(role_name));
            }
            identity_name(arn.resource, "federated-user").is_some()
        }
        _ => false,
    }
}

/// The resource field of the ARN that names an account's ROOT user, which every account
/// has and no IAM operation creates.
const IAM_ACCOUNT_ROOT_RESOURCE: &str = "root";

/// The name an identity ARN's resource field names, for an identity written
/// `<resource type>/<path…>/<name>`: the LAST `/`-separated segment, since the path is
/// optional and only the last segment is the name the account holds the identity under.
fn identity_name<'a>(resource: &'a str, resource_type: &str) -> Option<&'a str> {
    let named = resource.strip_prefix(resource_type)?.strip_prefix('/')?;
    named.split('/').next_back().filter(|name| !name.is_empty())
}

/// The role name an STS assumed-role session ARN names.
///
/// `sts:AssumeRole` reports the session as
/// `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`, and WHICH role
/// that is, is the tree's ONE reading of that form
/// (`::service_common::iam_role::assumed_role_session_role_name`): a session is read the same
/// way here, where the records of the account behind it are consulted, and wherever a call
/// made under one is authorized.
fn assumed_role_name(arn: &str) -> Option<&str> {
    ::service_common::iam_role::assumed_role_session_role_name(arn)
}

/// The user name an IAM user ARN names: the LAST segment of `user/<path…>/<name>`, since
/// the path is optional and only the last segment is the name.
fn iam_user_name(arn: &str) -> Option<&str> {
    identity_name(arn_resource(arn, "iam")?, "user")
}

/// The resource part of an ARN whose service segment is `service`.
fn arn_resource<'a>(arn: &'a str, service: &str) -> Option<&'a str> {
    let parsed = ::service_common::arn::parse(arn)?;
    (parsed.vendor == service).then_some(parsed.resource)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the denial sentence a document's explicit `Deny` is worded with ENDS at the clause
    /// naming that document — no terminating full stop follows it — whichever authority denied
    /// the call, so a caller that attributes a denial by matching that clause matches it.
    ///
    /// The rows span what the sentence generalises over: each kind of document the decision can
    /// be taken under (the three clauses [`authorize_use`] words, taken from the tree's own
    /// constants rather than re-spelled here), each kind of principal a refusal can name (an IAM
    /// user and an assumed-role session), and a different action and resource per row.
    #[test]
    fn an_explicit_deny_sentence_ends_at_the_document_it_names() {
        // (principal, action, resource, the clause naming the document that decided it)
        let rows = [
            (
                "arn:aws:iam::000000000000:user/alice",
                "kms:Encrypt",
                "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555",
                iam::RESOURCE_POLICY_EXPLICIT_DENY,
            ),
            (
                "arn:aws:sts::000000000000:assumed-role/Reader/session-1",
                "kms:Decrypt",
                "arn:aws:kms:eu-west-1:000000000000:key/66666666-7777-8888-9999-000000000000",
                iam::IDENTITY_POLICY_EXPLICIT_DENY,
            ),
            (
                "arn:aws:iam::000000000000:user/bob",
                "kms:GenerateDataKey",
                "arn:aws:kms:us-west-2:000000000000:key/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                iam::SESSION_POLICY_EXPLICIT_DENY,
            ),
        ];

        for (principal, action, resource, clause) in rows {
            let worded = explicit_deny_message(principal, action, resource, clause);
            // The head is the tree's one spelling of who was refused, what of, and on what; the
            // clause is the tree's one spelling of which document decided it. Neither is
            // re-spelled here, so this asserts the two are joined by a single space and that the
            // sentence stops there.
            let expected = format!(
                "{} {clause}",
                ::service_common::iam_authorization::not_authorized_to_perform(
                    principal, action, resource
                )
            );
            assert_eq!(
                worded, expected,
                "case {clause:?}: expected {expected:?}, got {worded:?}"
            );
            assert!(
                worded.ends_with(clause) && !worded.ends_with('.'),
                "case {clause:?}: the sentence must end at the document it names, got {worded:?}"
            );
        }

        // And the whole sentence of one row written out, so a change to either shared spelling is
        // caught here rather than only where a service's own suite reads it back off the wire.
        let principal = "arn:aws:iam::000000000000:user/alice";
        let key = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";
        let worded = explicit_deny_message(
            principal,
            "kms:Encrypt",
            key,
            iam::RESOURCE_POLICY_EXPLICIT_DENY,
        );
        let written_out = format!(
            "User: {principal} is not authorized to perform: kms:Encrypt on resource: {key} \
             with an explicit deny in a resource-based policy"
        );
        assert_eq!(
            worded, written_out,
            "case \"the sentence written out\": expected {written_out:?}, got {worded:?}"
        );
    }
}

