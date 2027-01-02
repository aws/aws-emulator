// SPDX-License-Identifier: CC0-1.0

//! What AUTHORIZES one request this service is serving: the bucket's own policy, and the
//! account the request says owns the bucket.
//!
//! A bucket policy is a RESOURCE-BASED policy, so it is in force on every request against
//! the bucket's resources — a read, a write, a copy's read of its source — and not only on
//! the public ones. "An explicit deny in any policy overrides any allow" (IAM's own
//! evaluation order), so a statement about the request whose `Effect` is `Deny` refuses the
//! call before it does anything, whatever an identity-based policy would have granted.
//!
//! The decision itself is the tree's ONE evaluation of IAM policy documents
//! (`service_common::iam_authorization`), which every other emulated service that enforces a
//! resource policy answers with. What this module adds is the half only S3 knows:
//!
//! * the CONTEXT the request carries — the condition keys a statement may be written over,
//!   taken from the request's own members ([`ObjectWriteContext`]) and from the facts this
//!   gate holds for every request ([`global_conditions`]: who the caller is, its unique id,
//!   which account it and the resource belong to, the Region the request addressed and the
//!   ADDRESS it was made from; [`multi_factor_auth_conditions`]: whether the credential that
//!   signed was MFA-backed) — so a clause over one of them is DECIDED rather than
//!   unknown, which is what makes a policy that conditions a write on an encryption header,
//!   or a grant that conditions a read on the resource's owning account, enforceable at all;
//! * the KEYS this service declares it models ([`PUBLISHED_CONDITION_KEYS`]): absence of one
//!   of these from the context means "the request carries no value", which IAM reads under a
//!   negated operator, an `IfExists` spelling and a `Null` clause, while absence of any other
//!   key leaves the statement undecided;
//! * the SENTENCE a refusal is worded in, which for an explicit deny is the one IAM
//!   publishes for that decision ([`crate::state::explicit_resource_policy_denial`]).
//!
//! Only a deny this evaluation could DECIDE refuses. A clause over a key this service does
//! not answer leaves its statement undecided, and reading an undecided `Deny` as a refusal
//! would refuse the bucket owner's own calls on every bucket whose policy conditions anything
//! this emulator does not model — so such a deny stands aside. A bucket carrying no policy
//! denies nothing.

use ::service_common::iam_authorization::{
    account_principals, resource_outcome_prepared, Decision, Outcome, PreparedDocument, Request,
};

use crate::state::{
    caller_principal_arn, connection_conditions, explicit_resource_policy_denial,
    ACCESS_DENIED_CODE, ACCESS_DENIED_MESSAGE, ACCESS_DENIED_STATUS, CALLED_VIA_KEY,
    SOURCE_IP_KEY, VIA_AWS_SERVICE_KEY,
};

/// The condition key saying whether the request arrived over a secure transport: "whether
/// the request was sent using SSL" (AWS General Reference, *Global condition context keys*).
///
/// This service ANSWERS it rather than leaving it open, because it knows: the emulator serves
/// every endpoint over TLS, so every request it judges arrived that way.
const SECURE_TRANSPORT_KEY: &str = "aws:SecureTransport";

/// The value that key carries, as IAM's boolean literals spell it.
const SECURE_TRANSPORT_VALUE: &str = "true";

/// The condition key an object write's `x-amz-acl` header answers (Amazon S3 User Guide,
/// *Actions, resources, and condition keys for Amazon S3*: `s3:x-amz-acl`).
const ACL_KEY: &str = "s3:x-amz-acl";

/// The condition key an object write's `x-amz-storage-class` header answers
/// (`s3:x-amz-storage-class`, same published list).
const STORAGE_CLASS_KEY: &str = "s3:x-amz-storage-class";

/// The condition key an object write's `x-amz-server-side-encryption` header answers
/// (`s3:x-amz-server-side-encryption`, same published list) — the key a policy that makes
/// encryption mandatory is written over.
const SERVER_SIDE_ENCRYPTION_KEY: &str = "s3:x-amz-server-side-encryption";

/// The condition key an object write's `x-amz-server-side-encryption-aws-kms-key-id` header
/// answers (`s3:x-amz-server-side-encryption-aws-kms-key-id`, same published list).
const KMS_KEY_ID_KEY: &str = "s3:x-amz-server-side-encryption-aws-kms-key-id";

/// The condition key an object write's `x-amz-server-side-encryption-customer-algorithm`
/// header answers (`s3:x-amz-server-side-encryption-customer-algorithm`, same published
/// list) — the key a policy that requires, or refuses, a CUSTOMER-provided key is written
/// over. The two other SSE-C headers answer no condition key of their own: the published
/// list carries this one, which is what says the write supplied its own key.
const SSE_CUSTOMER_ALGORITHM_KEY: &str = "s3:x-amz-server-side-encryption-customer-algorithm";

/// The condition key a copy's `x-amz-copy-source` header answers (`s3:x-amz-copy-source`,
/// same published list).
const COPY_SOURCE_KEY: &str = "s3:x-amz-copy-source";

/// The condition keys a CONDITIONAL WRITE's entity-tag preconditions answer (`s3:if-match`
/// and `s3:if-none-match`, same published list) — the keys a policy that makes overwrite
/// protection mandatory is written over.
///
/// Each names the request header of the same name as the request sent it, so a clause asking
/// whether the key is PRESENT is decided by whether the write carried that precondition at
/// all: a `Deny` of a write "unless" it carries `If-None-Match` is a statement about the
/// request's own head, exactly like the encryption-header clauses above.
const IF_MATCH_KEY: &str = "s3:if-match";
/// See [`IF_MATCH_KEY`].
const IF_NONE_MATCH_KEY: &str = "s3:if-none-match";

/// The condition key a copy's `x-amz-metadata-directive` header answers
/// (`s3:x-amz-metadata-directive`, same published list).
const METADATA_DIRECTIVE_KEY: &str = "s3:x-amz-metadata-directive";

/// The condition key naming the VERSION the request addressed (`s3:VersionId`, same published
/// list) — the key a policy that fences one version of an object off is written over.
///
/// It is the `versionId` the request itself named, so a call that names none carries no value
/// for it: the key is PUBLISHED, which is what makes a clause over it decide for such a call
/// rather than stand unknown. Answered by every decision taken over an address a `versionId`
/// can name ([`addressed_version_conditions`]).
const VERSION_ID_KEY: &str = "s3:VersionId";

/// The condition key naming the TAG KEYS an object write asks the object to carry
/// (`s3:RequestObjectTagKeys`, same published list), and the FAMILY naming each of those tags'
/// values (`s3:RequestObjectTag/<key>`) — the two keys a policy that fences tagged writes off
/// is written over.
///
/// The first is MULTI-VALUED — one value per tag key the write states — so it is decided under
/// IAM's set qualifiers, which is the form such a statement is written in
/// (`ForAnyValue:`/`ForAllValues:`). Both are answered from the tag set the REQUEST states
/// ([`ObjectWriteContext::tagging`], and the tag set a tagging call carries as its document),
/// so a write naming no tag states no key and both are decided as absent.
const REQUEST_OBJECT_TAG_KEYS_KEY: &str = "s3:RequestObjectTagKeys";
/// See [`REQUEST_OBJECT_TAG_KEYS_KEY`]. PUBLISHED by the gate that judges a request of this
/// service ([`super::request_authorization::denial`]), the way the tag families naming the
/// addressed resources' own tags are: the family is answered as a whole for every such request,
/// since what a write ASKS for is read off the request itself.
pub const REQUEST_OBJECT_TAG_CONDITION_KEY_FAMILY: &str = "s3:RequestObjectTag/";

/// The condition key a create's `x-amz-bucket-namespace` header answers
/// (`s3:x-amz-bucket-namespace`, named after the header the member is bound to the way every
/// other `s3:x-amz-…` key of the published list is) — the key a policy that confines an account
/// to one bucket namespace is written over.
///
/// "When you create a general purpose bucket, you can choose to create a bucket in the shared
/// global namespace or you can choose to create a bucket in your account regional namespace"
/// (`CreateBucketRequest$BucketNamespace`), so the value is the namespace the create named out
/// of that member's own set, and a create naming none carries no value for the key.
///
/// RECORDED BEHAVIOUR, and the authority for the spelling: a role whose only grant for
/// `s3:CreateBucket` is held under a clause over the bucket namespace creates in the namespace
/// that clause names and is refused in the other — so the key the create has to answer for such
/// a grant to be decided at all is this one, under this name.
const BUCKET_NAMESPACE_KEY: &str = "s3:x-amz-bucket-namespace";

/// The condition key saying HOW the request presented its credential — the crate's one spelling
/// of it ([`crate::state::request_auth_type`], whose docs carry the rule and the values).
///
/// It is PUBLISHED, so a request presenting no credential at all is decided as carrying no
/// value for the key rather than leaving a clause over it unknown.
const AUTH_TYPE_KEY: &str = crate::state::request_auth_type::CONDITION_KEY;

/// The condition key a LISTING's `max-keys` parameter answers (`s3:max-keys`, same published
/// list) — the key a bucket policy caps the size of an admitted listing with.
const MAX_KEYS_KEY: &str = "s3:max-keys";

/// The condition key a listing's `prefix` parameter answers (`s3:prefix`, same published
/// list) — the key a policy scopes a caller to one folder of a bucket with.
const PREFIX_KEY: &str = "s3:prefix";

/// The condition key a listing's `delimiter` parameter answers (`s3:delimiter`, same
/// published list).
const DELIMITER_KEY: &str = "s3:delimiter";

/// The global condition keys that name the calling PRINCIPAL, which this gate holds exactly
/// for every request it judges: "aws:PrincipalArn — the ARN of the principal that made the
/// request" and "aws:PrincipalAccount — the account the principal belongs to" (AWS General
/// Reference, *Global condition context keys*).
///
/// "For IAM roles, the request context returns the ARN of the role, not the ARN of the user
/// that assumed the role" (`aws:PrincipalArn`), so a request signed by an assumed-role
/// session answers that key with the ROLE's ARN — the identity whose policies are in force —
/// while the ARN a refusal names stays the session's, which is what STS reports for that
/// credential.
const PRINCIPAL_ARN_KEY: &str = "aws:PrincipalArn";
const PRINCIPAL_ACCOUNT_KEY: &str = "aws:PrincipalAccount";

/// The global condition key naming the UNIQUE ID of the principal that signed the request:
/// "aws:userid — the unique identifier of the principal making the request" (AWS General
/// Reference, *Global condition context keys*).
///
/// It is the very value `sts:GetCallerIdentity` reports as `UserId` for the credential
/// presented, which is why this gate answers it from the credential's own record rather
/// than composing one here: an IAM user's unique id for a long-term key, and
/// `<role id>:<session name>` for a role session — "when you specify a role session, the
/// unique id is the role id and the session name" — so a statement pinned to ONE named
/// session is decided for that session and for no other.
const USER_ID_KEY: &str = "aws:userid";

/// The global condition key naming the CLASS of the principal that signed the request — the
/// workspace's one spelling of it
/// ([`::service_common::temporary_credential_classes::PRINCIPAL_TYPE_CONDITION_KEY`]).
///
/// It is answered from the CREDENTIAL presented rather than from the identity it speaks for:
/// the same IAM user is behind a long-term key (`User`), a role session of a role it assumed
/// (`AssumedRole`) and a federated-user session (`FederatedUser`), and a statement
/// conditioned on this key selects exactly one of those.
const PRINCIPAL_TYPE_KEY: &str =
    ::service_common::temporary_credential_classes::PRINCIPAL_TYPE_CONDITION_KEY;

/// The global condition key naming the Region the request was made TO: "aws:RequestedRegion
/// — the Region that was called in the request" (AWS General Reference, *Global condition
/// context keys*).
///
/// The Region is the endpoint the client addressed, which for a signed request is the one in
/// its SigV4 credential scope ([`crate::state::request_region`]) — not a property of the
/// resource — so a policy that confines a principal, or a session, to one Region is decided
/// per request.
const REQUESTED_REGION_KEY: &str = "aws:RequestedRegion";

/// The global condition key saying whether the credential that signed the request was
/// obtained with multi-factor authentication: "whether multi-factor authentication (MFA) was
/// used to validate the temporary security credentials that made the request" (AWS General
/// Reference, *Global condition context keys*, `aws:MultiFactorAuthPresent`).
///
/// The gate ANSWERS it from the credential the request presented, because the registry that
/// minted the credential records whether its mint satisfied an MFA challenge
/// ([`multi_factor_auth_conditions`]). It is PUBLISHED, so the key's ABSENCE is decided too:
/// "this key is present in the request context only when the principal uses temporary
/// credentials", so a request signed with a long-term access key carries no value for it, and
/// an `…IfExists` clause over it — the spelling a "deny unless MFA" statement is written in —
/// holds on such a request while a clause without the suffix does not.
const MULTI_FACTOR_AUTH_PRESENT_KEY: &str = "aws:MultiFactorAuthPresent";

/// The global condition key naming the instant the SESSION whose credential signed the
/// request was issued: "the date and time that temporary security credentials were issued"
/// (AWS General Reference, *Global condition context keys*, `aws:TokenIssueTime`).
///
/// The gate ANSWERS it from the credential the request presented, because the registry that
/// minted it records that instant (`sts_store::Caller::token_issue_time`), and it is
/// PUBLISHED for the same reason the MFA key is: "this key is present in the request context
/// only when the principal uses temporary credentials", so a request signed with a long-term
/// access key carries no value for it and the key's ABSENCE is decided rather than unknown.
///
/// A `Deny` conditioned on it with `DateLessThan` is the shape that revokes every session a
/// role issued before a cut-off (the `AWSRevokeOlderSessions` policy an administrator attaches
/// to a role), and such a statement can only decide — rather than leave its refusal
/// undecided, which words it as if nothing had granted the action — where the request answers
/// the key.
const TOKEN_ISSUE_TIME_KEY: &str = "aws:TokenIssueTime";

/// The global condition keys naming the NETWORK PATH a request travelled inside the account's
/// own network: "`aws:SourceVpc` — the VPC the request came through" and "`aws:VpcSourceIp` —
/// the IP address from which a request is made, present only when the request is made through a
/// VPC endpoint" (AWS General Reference, *Global condition context keys*). They are the pair a
/// bucket policy confining a bucket to one VPC is written over.
///
/// The gate ANSWERS them, which is why they are PUBLISHED: a request made by code an emulated
/// service placed inside a VPC carries the VPC it leaves from and the private address of the
/// interface it leaves on, recorded against the credential that run's calls are signed with
/// (`service_common::vpc_attributed_calls`), and every other request travelled no such path
/// and carries neither — so a `Deny` of every caller whose `aws:SourceVpc` is not the account's
/// VPC refuses a direct client, the negated comparison being satisfied by the absence, while the
/// compute inside that VPC is served.
///
/// `aws:SourceVpce` — "the endpoint identifier" a request came through — is deliberately NOT
/// among them: this emulator records which VPC a placed run leaves from and not which of that
/// VPC's endpoints a given call traversed, so a clause over that key stays undecided rather than
/// being decided from a value nothing established.
const SOURCE_VPC_KEY: &str = "aws:SourceVpc";
/// See [`SOURCE_VPC_KEY`].
const VPC_SOURCE_IP_KEY: &str = "aws:VpcSourceIp";

/// "`aws:SourceVpce` — the endpoint identifier" a request came through (AWS General Reference,
/// *Global condition context keys*), the third key of that family.
///
/// It is published ONLY for a request this gate knows travelled NO VPC path at all — one made
/// with a credential no run placed in a VPC was handed — for which all three keys are absent
/// together. For a request a placed run DID make, this emulator records the VPC its interfaces
/// sit in and not which of that VPC's endpoints a given call traversed, so the key is left
/// unpublished there and a clause over it keeps the fail-closed reading: it grants nothing and
/// weakens no refusal, rather than being decided from a value nothing established
/// ([`super::request_authorization::published_keys`]).
pub const SOURCE_VPC_ENDPOINT_KEY: &str = "aws:SourceVpce";
/// The global condition key naming the site the request states it was referred from, the ONE
/// spelling of it this crate holds ([`crate::state::stated_referer`], whose docs carry the
/// rule and where the value is read from).
///
/// It is PUBLISHED, so a request stating no `Referer` is decided as carrying no value for the
/// key rather than leaving a clause over it unknown.
const REFERER_KEY: &str = crate::state::stated_referer::CONDITION_KEY;

/// The global condition key naming the account that OWNS the resource the request addressed
/// ("aws:ResourceAccount", same published list).
///
/// This gate ANSWERS it rather than leaving it open, because it knows: this emulator serves
/// ONE account, and that account owns every bucket it holds — the same fact the
/// confused-deputy guard of every operation is decided by
/// ([`expected_bucket_owner_refusal`]). The owning account is not in a bucket's own ARN
/// (`arn:aws:s3:::<bucket>` carries no account segment), which is why it is answered from the
/// account this emulator serves rather than parsed out of the resource.
const RESOURCE_ACCOUNT_KEY: &str = "aws:ResourceAccount";

/// The global condition key naming the organization the CALLING principal's account belongs
/// to: "aws:PrincipalOrgID — the identifier of the organization in AWS Organizations to which
/// the requesting principal belongs" (same published list), which is what a bucket policy
/// confining a bucket to one organization is written over.
const PRINCIPAL_ORG_ID_KEY: &str = "aws:PrincipalOrgID";

/// The global condition key naming the organization the account that OWNS the addressed
/// resource belongs to: "aws:ResourceOrgID — the identifier of the organization in AWS
/// Organizations to which the accessed resource belongs", the other operand of that same
/// perimeter comparison.
///
/// This emulator serves ONE account and that account owns every bucket it holds — the fact
/// [`RESOURCE_ACCOUNT_KEY`] is answered from — so the resource's organization IS the calling
/// account's and both keys carry one value.
const RESOURCE_ORG_ID_KEY: &str = "aws:ResourceOrgID";

/// The global condition keys naming the resource a CROSS-SERVICE call was made on behalf of
/// and the account that resource belongs to: "aws:SourceArn — the ARN of the resource making
/// a service-to-service request" and "aws:SourceAccount — the account the resource making the
/// request belongs to" (AWS General Reference, *Global condition context keys*).
///
/// They are the two keys a grant to a SERVICE PRINCIPAL is scoped by, so only a request
/// another service made as its own service principal carries a value for them
/// ([`service_principal_conditions`]).
const SOURCE_ARN_KEY: &str = "aws:SourceArn";
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// The keys a decision about a request another service made AS ITS OWN SERVICE PRINCIPAL
/// publishes beside [`PUBLISHED_CONDITION_KEYS`]: such a call knows each of them exactly (the
/// resource it acts for and that resource's account), so a statement asking whether one is
/// present — rather than what it equals — is decided rather than left undecided.
///
/// A request no such call was recorded for carries neither, so neither is published for it:
/// this service answers a key only where it knows the value.
pub const SERVICE_PRINCIPAL_CONDITION_KEYS: &[&str] = &[SOURCE_ARN_KEY, SOURCE_ACCOUNT_KEY];

/// The two pairs above, for a call made on behalf of `source_arn` in `source_account`.
#[must_use]
pub fn service_principal_conditions(
    source_arn: &str,
    source_account: &str,
) -> Vec<(String, String)> {
    vec![
        (SOURCE_ARN_KEY.to_string(), source_arn.to_string()),
        (SOURCE_ACCOUNT_KEY.to_string(), source_account.to_string()),
    ]
}

/// The two condition keys that name the ACCESS POINT a request was made through: its ARN
/// ("s3:DataAccessPointArn") and the account that owns it ("s3:DataAccessPointAccount"),
/// both of S3's own published list (Amazon S3 User Guide, *Amazon S3 condition key
/// examples*).
///
/// They are what a bucket policy DELEGATES access control to its access points with — a
/// statement admitting any principal "when" the call came through an access point of the
/// bucket's own account — so this gate answers them for a request that came through one and
/// reports them ABSENT for one addressed to the bucket directly, which is exactly the
/// difference such a statement is written over.
const DATA_ACCESS_POINT_ARN_KEY: &str = "s3:DataAccessPointArn";
const DATA_ACCESS_POINT_ACCOUNT_KEY: &str = "s3:DataAccessPointAccount";

/// Every condition key a request judged here carries a value for when its member is present,
/// and so DECLARES this service models — the keys whose absence from the context is decided
/// ("the request carries none") rather than unknown. Every other key keeps the undecided
/// reading, which refuses nothing.
///
/// The keys that name the CALLER and its credential are last, because only a decision that
/// resolved the signing identity can answer them: [`CALLER_FREE_CONDITION_KEYS`] is this list
/// without them, and `the_two_published_lists_differ_by_the_caller_keys` in this module's
/// tests holds the two to that relation.
pub const PUBLISHED_CONDITION_KEYS: &[&str] = &[
    SECURE_TRANSPORT_KEY,
    SOURCE_IP_KEY,
    VIA_AWS_SERVICE_KEY,
    CALLED_VIA_KEY,
    REFERER_KEY,
    ACL_KEY,
    STORAGE_CLASS_KEY,
    SERVER_SIDE_ENCRYPTION_KEY,
    KMS_KEY_ID_KEY,
    SSE_CUSTOMER_ALGORITHM_KEY,
    COPY_SOURCE_KEY,
    METADATA_DIRECTIVE_KEY,
    IF_MATCH_KEY,
    IF_NONE_MATCH_KEY,
    VERSION_ID_KEY,
    REQUEST_OBJECT_TAG_KEYS_KEY,
    BUCKET_NAMESPACE_KEY,
    AUTH_TYPE_KEY,
    MAX_KEYS_KEY,
    PREFIX_KEY,
    DELIMITER_KEY,
    DATA_ACCESS_POINT_ARN_KEY,
    DATA_ACCESS_POINT_ACCOUNT_KEY,
    RESOURCE_ACCOUNT_KEY,
    PRINCIPAL_ARN_KEY,
    PRINCIPAL_ACCOUNT_KEY,
    USER_ID_KEY,
    PRINCIPAL_TYPE_KEY,
    REQUESTED_REGION_KEY,
    MULTI_FACTOR_AUTH_PRESENT_KEY,
    TOKEN_ISSUE_TIME_KEY,
    SOURCE_VPC_KEY,
    VPC_SOURCE_IP_KEY,
    PRINCIPAL_ORG_ID_KEY,
    RESOURCE_ORG_ID_KEY,
];

/// The keys a decision taken WITHOUT the caller resolved publishes ([`policy_denial`], whose
/// principal is this service's own stand-in rather than the identity that signed): every key
/// above except the ones naming the caller and its credential.
///
/// Publishing a key is saying this service ANSWERS it, and a key published with no value is
/// decided as ABSENT — which a negated clause over it HOLDS for. So a gate that cannot name
/// the caller must not publish the caller's keys: a clause over them stays undecided there,
/// and only [`super::request_authorization::denial`], which resolved the signing identity,
/// decides one.
pub const CALLER_FREE_CONDITION_KEYS: &[&str] = &[
    SECURE_TRANSPORT_KEY,
    SOURCE_IP_KEY,
    VIA_AWS_SERVICE_KEY,
    CALLED_VIA_KEY,
    REFERER_KEY,
    ACL_KEY,
    STORAGE_CLASS_KEY,
    SERVER_SIDE_ENCRYPTION_KEY,
    KMS_KEY_ID_KEY,
    SSE_CUSTOMER_ALGORITHM_KEY,
    COPY_SOURCE_KEY,
    METADATA_DIRECTIVE_KEY,
    IF_MATCH_KEY,
    IF_NONE_MATCH_KEY,
    VERSION_ID_KEY,
    REQUEST_OBJECT_TAG_KEYS_KEY,
    BUCKET_NAMESPACE_KEY,
    AUTH_TYPE_KEY,
    MAX_KEYS_KEY,
    PREFIX_KEY,
    DELIMITER_KEY,
    DATA_ACCESS_POINT_ARN_KEY,
    DATA_ACCESS_POINT_ACCOUNT_KEY,
    RESOURCE_ACCOUNT_KEY,
];

/// The condition keys ONE OBJECT WRITE answers out of the request itself
/// ([`ObjectWriteContext::conditions`]): the transport every endpoint of this emulator serves,
/// the `Referer` the request may state, and one per write member a bucket policy can be
/// written over.
///
/// A decision taken over an object write that is NOT a request this service is serving — the
/// write another service makes FOR a caller, such as the object a query's results are saved
/// as — publishes exactly these: it knows each of them from the write it is about to make, and
/// knows nothing about the connection or the credential, so a clause over any other key stays
/// undecided there. Publishing a key is saying the decision ANSWERS it, and a published key
/// with no value is decided as ABSENT — which is what makes a policy written over the presence
/// of the encryption header decide such a write at all.
pub const OBJECT_WRITE_CONDITION_KEYS: &[&str] = &[
    SECURE_TRANSPORT_KEY,
    REFERER_KEY,
    ACL_KEY,
    STORAGE_CLASS_KEY,
    SERVER_SIDE_ENCRYPTION_KEY,
    KMS_KEY_ID_KEY,
    SSE_CUSTOMER_ALGORITHM_KEY,
    COPY_SOURCE_KEY,
    METADATA_DIRECTIVE_KEY,
    IF_MATCH_KEY,
    IF_NONE_MATCH_KEY,
    AUTH_TYPE_KEY,
];

/// The keys of [`PUBLISHED_CONDITION_KEYS`] that only the FULL gate can answer — who the
/// caller is, which account it belongs to, its unique id, the class of credential it signed
/// with, whether that credential was MFA-backed, the Region the request addressed, which that
/// gate reads off the request itself, the NETWORK PATH it travelled, which is read off the
/// credential it presented ([`SOURCE_VPC_KEY`]), and the ORGANIZATION the calling account
/// belongs to, which is read out of AWS Organizations' own store and so is reachable only
/// where the engine is ([`PRINCIPAL_ORG_ID_KEY`], [`RESOURCE_ORG_ID_KEY`]) — which are the
/// difference between the two lists above; see
/// `the_two_published_lists_differ_by_the_caller_keys`.
#[cfg(test)]
const CALLER_CONDITION_KEYS: &[&str] = &[
    PRINCIPAL_ARN_KEY,
    PRINCIPAL_ACCOUNT_KEY,
    USER_ID_KEY,
    PRINCIPAL_TYPE_KEY,
    REQUESTED_REGION_KEY,
    MULTI_FACTOR_AUTH_PRESENT_KEY,
    TOKEN_ISSUE_TIME_KEY,
    SOURCE_VPC_KEY,
    VPC_SOURCE_IP_KEY,
    PRINCIPAL_ORG_ID_KEY,
    RESOURCE_ORG_ID_KEY,
];

/// The global condition key a gate answers from the account this emulator serves, for EVERY
/// request: which account owns the resource addressed ([`RESOURCE_ACCOUNT_KEY`]).
///
/// A clause over it is therefore DECIDED rather than left open, which is what makes a grant
/// scoped to the resource's owner — the shape a publishing or deployment role's policy is
/// written in — enforceable at all.
///
/// ONE place, so the bucket-policy half ([`policy_denial`]) and the full authorization gate
/// ([`super::request_authorization::denial`]) judge one document alike.
#[must_use]
pub fn resource_conditions() -> Vec<(String, String)> {
    vec![(
        RESOURCE_ACCOUNT_KEY.to_string(),
        ::engine::emulator_account_id().to_string(),
    )]
}

/// The condition values the two ORGANIZATION keys carry: the id of the organization the
/// calling account belongs to, under the key naming the PRINCIPAL's organization and under the
/// key naming the organization of the account that owns the addressed resource — one value,
/// because this emulator serves one account and that account owns every bucket it holds
/// ([`RESOURCE_ORG_ID_KEY`]).
///
/// `organization` is what AWS Organizations holds for this account
/// (`Caller::organization`), so this service and `organizations:DescribeOrganization` answer
/// one membership. An account that belongs to NO organization contributes no value for either
/// key, which is what AWS does ("included in the request context only if the principal is a
/// member of an organization"); both keys stay published ([`PUBLISHED_CONDITION_KEYS`]), so a
/// clause over one of them is decided from that absence rather than left undecided.
#[must_use]
pub fn organization_conditions(organization: Option<&str>) -> Vec<(String, String)> {
    organization
        .map(|organization| {
            vec![
                (PRINCIPAL_ORG_ID_KEY.to_string(), organization.to_string()),
                (RESOURCE_ORG_ID_KEY.to_string(), organization.to_string()),
            ]
        })
        .unwrap_or_default()
}

/// [`resource_conditions`] together with the keys naming the PRINCIPAL that signed the
/// request — who it is ([`PRINCIPAL_ARN_KEY`]), which account it belongs to
/// ([`PRINCIPAL_ACCOUNT_KEY`]) and its unique id ([`USER_ID_KEY`]) — the Region the
/// request addressed ([`REQUESTED_REGION_KEY`]) and what the CONNECTION it arrived on says
/// about it ([`crate::state::connection_conditions`]: the address it was made from, and that
/// no other service made it on the caller's behalf).
///
/// `identity_arn` is the ARN of the identity whose policies are in force — the ROLE behind an
/// assumed-role session, the user behind a long-term key (see [`PRINCIPAL_ARN_KEY`]) — and
/// `user_id` the unique id of the principal the credential itself speaks for, which for a
/// session is the session's own and not the role's. Only a
/// decision that RESOLVED the signing identity may use this, and it publishes
/// [`PUBLISHED_CONDITION_KEYS`]: a caller speaking for nobody carries neither an ARN nor a
/// unique id, so its principal keys are reported absent rather than guessed, while a gate
/// holding no identity at all publishes [`CALLER_FREE_CONDITION_KEYS`] and leaves a clause
/// over them undecided. `requested_region` is answered for every request, whatever it signed
/// with, because the endpoint it addressed is a property of the request alone.
#[must_use]
pub fn global_conditions(
    identity_arn: &str,
    user_id: &str,
    requested_region: &str,
) -> Vec<(String, String)> {
    let mut context = resource_conditions();
    // What the CONNECTION this request arrived on answers, which is a fact of the request
    // alone like the endpoint it addressed: the address it was made from, against which a
    // clause confining a grant — or a refusal — to a set of addresses is decided, and whether
    // another service made the call on the caller's behalf.
    context.extend(connection_conditions());
    if !requested_region.is_empty() {
        context.push((
            REQUESTED_REGION_KEY.to_string(),
            requested_region.to_string(),
        ));
    }
    if !user_id.is_empty() {
        context.push((USER_ID_KEY.to_string(), user_id.to_string()));
    }
    if identity_arn.is_empty() {
        return context;
    }
    context.push((PRINCIPAL_ARN_KEY.to_string(), identity_arn.to_string()));
    // The account is read out of the principal's ARN through the tree's one ARN parse, so an
    // ARN carrying none reports no account rather than a guess.
    if let Some(account) = ::service_common::arn::parse(identity_arn)
        .map(|parsed| parsed.account.to_string())
        .filter(|account| !account.is_empty())
    {
        context.push((PRINCIPAL_ACCOUNT_KEY.to_string(), account));
    }
    context
}

/// What the request's MFA key ([`MULTI_FACTOR_AUTH_PRESENT_KEY`]) answers for the credential
/// that signed it: one pair when the credential carries a value for the key, and NOTHING when
/// it carries none — a long-term access key, where the key is simply not in the request
/// context.
///
/// `present` is what the credential itself says
/// (`sts_store::Caller::multi_factor_auth_present`), read there rather than decided here, so
/// this service and every other one handed the same credential answer the key alike. The
/// value is IAM's boolean literal, which is what a `Bool` clause compares against.
#[must_use]
pub fn multi_factor_auth_conditions(present: Option<bool>) -> Vec<(String, String)> {
    present
        .map(|present| {
            (
                MULTI_FACTOR_AUTH_PRESENT_KEY.to_string(),
                present.to_string(),
            )
        })
        .into_iter()
        .collect()
}

/// What the request's SESSION-ISSUE-TIME key ([`TOKEN_ISSUE_TIME_KEY`]) answers for the
/// credential that signed it: one pair when the credential belongs to a session, and NOTHING
/// when it belongs to none — a long-term access key, where the key is simply not in the
/// request context.
///
/// `issued_at` is the instant the registry recorded for the session
/// (`sts_store::Caller::token_issue_time`), read there rather than rendered here, so this
/// service and every other one handed the same credential answer the key with the same text.
#[must_use]
pub fn token_issue_time_conditions(issued_at: Option<&str>) -> Vec<(String, String)> {
    issued_at
        .map(|issued_at| (TOKEN_ISSUE_TIME_KEY.to_string(), issued_at.to_string()))
        .into_iter()
        .collect()
}

/// The two keys naming the ACCESS POINT `route` a request came through
/// ([`DATA_ACCESS_POINT_ARN_KEY`], [`DATA_ACCESS_POINT_ACCOUNT_KEY`]), for the decision
/// taken on that request.
///
/// Only a request that really came through an access point carries them: both keys are
/// published ([`PUBLISHED_CONDITION_KEYS`]), so a request addressed to the bucket directly
/// answers them as absent and a statement conditioned on them does not admit it.
#[must_use]
pub fn access_point_conditions(
    route: &crate::state::access_points::AccessPointRoute,
) -> Vec<(String, String)> {
    vec![
        (DATA_ACCESS_POINT_ARN_KEY.to_string(), route.arn.clone()),
        (
            DATA_ACCESS_POINT_ACCOUNT_KEY.to_string(),
            route.account_id.clone(),
        ),
    ]
}

/// The number of keys a listing returns when the request names no `max-keys`: "sets the
/// maximum number of keys returned in the response. By default, the action returns up to
/// 1,000 key names" (`ListObjectsV2Request$MaxKeys`), so that is the figure a clause over
/// [`MAX_KEYS_KEY`] is decided against for a request that names none — the listing it would
/// return is that large.
pub const DEFAULT_MAX_KEYS: i32 = 1_000;

/// The members of a LISTING a bucket policy may be written over, as the request carried them.
///
/// One value per published listing condition key; the size of the listing is always known
/// (see [`DEFAULT_MAX_KEYS`]), while a `prefix` and a `delimiter` the request does not carry
/// are absent, which is itself part of the decision — a policy admitting a listing only
/// "when" it names a prefix refuses one that names none.
#[derive(Debug, Default, Clone, Copy)]
pub struct ListingContext<'a> {
    /// `max-keys` — the largest number of keys the listing may return.
    pub max_keys: Option<i32>,
    /// `prefix` — the key prefix the listing is confined to.
    pub prefix: Option<&'a str>,
    /// `delimiter` — the character the listing rolls common prefixes up on.
    pub delimiter: Option<&'a str>,
}

impl ListingContext<'_> {
    /// The request's condition context: the secure transport every endpoint of this emulator
    /// serves, the effective size of the listing, and one pair per member the request
    /// carried.
    #[must_use]
    pub fn conditions(&self) -> Vec<(String, String)> {
        let mut context = ObjectWriteContext::default().conditions();
        context.push((
            MAX_KEYS_KEY.to_string(),
            self.max_keys.unwrap_or(DEFAULT_MAX_KEYS).to_string(),
        ));
        for (key, value) in [(PREFIX_KEY, self.prefix), (DELIMITER_KEY, self.delimiter)] {
            if let Some(value) = value {
                context.push((key.to_string(), value.to_string()));
            }
        }
        context
    }
}

/// The members of an object write a bucket policy may be written over, as the request carried
/// them.
///
/// One value per published S3 request-header condition key, `None` for a header the request
/// does not carry — which is itself part of the decision: a policy denying a write "unless"
/// it names an encryption algorithm is a clause that HOLDS exactly when the header is absent.
#[derive(Debug, Default, Clone, Copy)]
pub struct ObjectWriteContext<'a> {
    /// `x-amz-acl` — the canned ACL the write names.
    pub acl: Option<&'a str>,
    /// `x-amz-storage-class` — the class the write asks the object to be stored in.
    pub storage_class: Option<&'a str>,
    /// `x-amz-server-side-encryption` — the algorithm the write asks for.
    pub server_side_encryption: Option<&'a str>,
    /// `x-amz-server-side-encryption-aws-kms-key-id` — the KMS key the write names.
    pub kms_key_id: Option<&'a str>,
    /// `x-amz-server-side-encryption-customer-algorithm` — the algorithm a write supplying
    /// its OWN key names.
    pub sse_customer_algorithm: Option<&'a str>,
    /// `x-amz-copy-source` — the object a copy reads, for the write half of a copy.
    pub copy_source: Option<&'a str>,
    /// `x-amz-metadata-directive` — whether a copy keeps or replaces the source's metadata.
    pub metadata_directive: Option<&'a str>,
    /// `If-Match` — the entity tag the write requires the addressed key to hold.
    pub if_match: Option<&'a str>,
    /// `If-None-Match` — the entity tag the write requires the addressed key NOT to hold,
    /// which is `*` for the write that must not overwrite anything.
    pub if_none_match: Option<&'a str>,
    /// `versionId` — the version of the object the request addressed, for a call that names
    /// one ([`VERSION_ID_KEY`]).
    pub version_id: Option<&'a str>,
    /// `x-amz-tagging` — the tag set the write asks the object to carry, as the request states
    /// it: an `application/x-www-form-urlencoded` string (`PutObjectRequest$Tagging`), which is
    /// what the request-object-tag keys are read from ([`REQUEST_OBJECT_TAG_KEYS_KEY`]).
    pub tagging: Option<&'a str>,
    /// `x-amz-bucket-namespace` — the namespace a create asks for its bucket
    /// ([`BUCKET_NAMESPACE_KEY`]).
    pub bucket_namespace: Option<&'a str>,
}

impl ObjectWriteContext<'_> {
    /// The request's condition context: the secure transport every endpoint of this emulator
    /// serves, the `Referer` the request stated where it stated one
    /// ([`crate::state::stated_referer`]), HOW it presented its credential
    /// ([`crate::state::request_auth_type`]), plus one pair per member the request carried.
    pub fn conditions(&self) -> Vec<(String, String)> {
        let mut context = vec![(
            SECURE_TRANSPORT_KEY.to_string(),
            SECURE_TRANSPORT_VALUE.to_string(),
        )];
        context.extend(crate::state::stated_referer::conditions());
        context.extend(crate::state::request_auth_type::conditions());
        for (key, value) in [
            (ACL_KEY, self.acl),
            (STORAGE_CLASS_KEY, self.storage_class),
            (SERVER_SIDE_ENCRYPTION_KEY, self.server_side_encryption),
            (KMS_KEY_ID_KEY, self.kms_key_id),
            (SSE_CUSTOMER_ALGORITHM_KEY, self.sse_customer_algorithm),
            (COPY_SOURCE_KEY, self.copy_source),
            (METADATA_DIRECTIVE_KEY, self.metadata_directive),
            (IF_MATCH_KEY, self.if_match),
            (IF_NONE_MATCH_KEY, self.if_none_match),
            (VERSION_ID_KEY, self.version_id),
            (BUCKET_NAMESPACE_KEY, self.bucket_namespace),
        ] {
            if let Some(value) = value {
                context.push((key.to_string(), value.to_string()));
            }
        }
        if let Some(tagging) = self.tagging {
            context.extend(request_object_tag_conditions(&stated_tags(tagging)));
        }
        context
    }
}

/// The tag set an `x-amz-tagging` header states, as the pairs it carries.
///
/// "The tag-set for the object. The tag-set must be encoded as URL Query parameters"
/// (`PutObjectRequest$Tagging`), read with the runtime's own parser for that grammar — the
/// same reading the tag set itself is built by ([`crate::state::tag_set_from_header`]), so the
/// keys a policy is decided against are the keys the object would carry.
fn stated_tags(tagging: &str) -> Vec<(String, String)> {
    ::aws_smithy_schema_server::query::parse_form_urlencoded(tagging.as_bytes())
}

/// What the tag set `tags` a request STATES answers the request-object-tag keys with: one value
/// of the multi-valued [`REQUEST_OBJECT_TAG_KEYS_KEY`] per tag key, and one member of the
/// [`REQUEST_OBJECT_TAG_CONDITION_KEY_FAMILY`] per tag, carrying that tag's value.
///
/// ONE place, so a write that states its tag set in a HEADER and a tagging call that states it
/// as a DOCUMENT answer the same keys with the same values — the two ways a request asks for a
/// tag set.
#[must_use]
pub fn request_object_tag_conditions(tags: &[(String, String)]) -> Vec<(String, String)> {
    let mut context = Vec::with_capacity(tags.len() * 2);
    for (key, value) in tags {
        context.push((REQUEST_OBJECT_TAG_KEYS_KEY.to_string(), key.clone()));
        context.push((
            format!("{REQUEST_OBJECT_TAG_CONDITION_KEY_FAMILY}{key}"),
            value.clone(),
        ));
    }
    context
}

/// The condition context a request that carries none of the write members answers with: the
/// secure transport alone, which is what a read's own clauses are judged against.
pub fn read_conditions() -> Vec<(String, String)> {
    ObjectWriteContext::default().conditions()
}

/// The condition keys a call ANOTHER SERVICE makes over one of this service's buckets FOR a
/// caller answers ([`performed_call_conditions`]): the transport alone.
///
/// Such a call is not a request this service is serving, so nothing of the connection it arrived
/// on or the credential it presented is known about it and a clause over any other key stays
/// undecided there — the same fail-closed reading
/// [`OBJECT_WRITE_CONDITION_KEYS`] records for the object write the same kind of caller makes.
/// The transport it DOES know, because this emulator serves every endpoint over TLS.
pub const PERFORMED_CALL_CONDITION_KEYS: &[&str] = &[SECURE_TRANSPORT_KEY];

/// The condition context of a call another service makes over one of this service's buckets FOR
/// a caller — the read of where a bucket resides that verifies a destination, say.
///
/// One pair: the transport. Every endpoint of this emulator is served over TLS, so
/// "whether the request was sent using SSL" is answered `true` for such a call exactly as it is
/// for a request arriving here directly ([`SECURE_TRANSPORT_KEY`]) — which is what makes the
/// guardrail a destination bucket routinely carries, a `Deny` of `s3:*` whenever that key is
/// `false`, leave such a call alone instead of refusing it.
///
/// Nothing else is stated, because nothing else is known about a call this service is not the
/// one serving: no `Referer` travels on it and it arrived on no connection of this service's,
/// so every other clause keeps its fail-closed reading.
#[must_use]
pub fn performed_call_conditions() -> Vec<(String, String)> {
    vec![(
        SECURE_TRANSPORT_KEY.to_string(),
        SECURE_TRANSPORT_VALUE.to_string(),
    )]
}

/// The same, for a call ADDRESSING one version of an object: the keys every request answers,
/// plus the version the request named ([`VERSION_ID_KEY`]).
///
/// ONE place, so every operation that addresses a version — the read, the HEAD, the delete, the
/// tag-set call, the copy's read of its source — answers the key with the version IT named, and
/// a call naming none answers it with nothing.
#[must_use]
pub fn addressed_version_conditions(version_id: Option<&str>) -> Vec<(String, String)> {
    ObjectWriteContext {
        version_id,
        ..Default::default()
    }
    .conditions()
}

/// Why the bucket's `policy` refuses the calling principal `action` on `resource` — the
/// sentence IAM publishes for an explicit deny in a resource-based policy — or `None` when it
/// leaves the call alone.
///
/// The principal is the one a credentialed request here speaks for
/// ([`caller_principal_arn`]) together with the spellings that name its whole account, since
/// a statement denying the account refuses each of its principals. Only a DENY is reported:
/// this emulator serves one account and the caller is that account, so a document that says
/// nothing about the request leaves the bucket's own owner able to act on it.
///
/// This decision does NOT resolve the signing identity — the principal above is this
/// service's stand-in for the account itself — so it answers only the facts of the request
/// and of the resource: the resource's owning account ([`resource_conditions`]) and what the
/// connection it arrived on says about it ([`crate::state::connection_conditions`]). It
/// publishes [`CALLER_FREE_CONDITION_KEYS`]: a clause over who the caller is stays undecided
/// here rather than being decided against a principal nothing read off the request.
pub fn policy_denial(
    policy: Option<&str>,
    action: &str,
    resource: &str,
    conditions: &[(String, String)],
) -> Option<String> {
    let policy = policy?;
    let caller = caller_principal_arn();
    let mut principals = vec![caller.clone()];
    principals.extend(account_principals(&caller));
    let mut context = conditions.to_vec();
    context.extend(resource_conditions());
    context.extend(connection_conditions());
    let outcome = resource_outcome_prepared(
        &PreparedDocument::read(policy),
        &Request::new(action, resource, &principals)
            .with_context(&context)
            .with_published_keys(CALLER_FREE_CONDITION_KEYS),
    );
    deny_is_decided(&outcome, CALLER_FREE_CONDITION_KEYS)
        .then(|| explicit_resource_policy_denial(action, resource))
}

/// Whether `outcome` is a deny this decision could DECIDE — the only kind that refuses.
///
/// A key the decision needed and this service does not answer leaves the statement undecided,
/// and the evaluation's reading of an undecided `Deny` is that it still refuses — fail-closed,
/// which is right where a GRANT is at stake and wrong for a refusal, because it would refuse
/// calls on every bucket whose policy conditions anything nothing here models. A key the
/// decision DID publish is decided by its absence, so a report of one says only that the
/// request carried no value for it.
///
/// `published` is the list THIS decision published ([`PUBLISHED_CONDITION_KEYS`] where the
/// signing identity was resolved, [`CALLER_FREE_CONDITION_KEYS`] where it was not), because
/// "answered" is a property of the decision rather than of the service: a principal key the
/// caller-free decision could not answer must leave its statement undecided there even though
/// the full gate answers it.
///
/// One place, so the bucket-policy half ([`policy_denial`]) and the full authorization gate
/// ([`super::request_authorization::denial`]) read an undecided deny the same way.
#[must_use]
pub fn deny_is_decided(outcome: &Outcome, published: &[&str]) -> bool {
    outcome.decision == Decision::Denied
        && !outcome
            .required_context_keys
            .iter()
            .any(|key| !models(key, published))
}

/// Whether the decision that published `published` ANSWERS the condition key `key`, compared
/// the way a condition key's name is compared everywhere.
fn models(key: &str, published: &[&str]) -> bool {
    published
        .iter()
        .any(|known| known.eq_ignore_ascii_case(key))
}

/// Why a request naming `expected` as the account that owns the bucket it addresses is
/// refused, or `None` for one that names the owner or names no account at all.
///
/// TWO refusals, in this order, because they say different things about the request:
///
/// * a value that is not an AWS account id at all — anything but the twelve decimal digits an
///   account id carries ([`crate::state::is_account_id`]) — is a MALFORMED parameter,
///   refused [`crate::state::INVALID_BUCKET_OWNER_CODE`] at 400 naming the rejected value,
///   before any owner is compared: nothing can be said about ownership from a value that
///   names no account;
/// * a well-formed account id that is not the owner of a bucket this emulator HOLDS is the
///   confused-deputy guard the request asked for — "The account ID of the expected bucket
///   owner. If the account ID that you provide does not match the actual owner of the bucket,
///   the request fails with the HTTP status code 403 Forbidden (access denied)", the
///   `ExpectedBucketOwner` member every bucket and object operation of this model binds to
///   `x-amz-expected-bucket-owner`. This emulator serves ONE account, so that account owns
///   every bucket it holds and any other well-formed id names an owner no bucket here has.
///
/// Keeping them apart is what lets a client tell "I sent a bad value for this parameter"
/// from "this bucket belongs to another account": the first is its own request to fix, the
/// second a cross-account grant.
///
/// `bucket_resolves` is the caller's own answer to whether the bucket it addressed is one
/// this emulator holds ([`super::holds_addressed_bucket`] is how a handler answers it), and
/// the ownership half is taken only when it is `true`: a bucket there is none of has no owner
/// to compare, so the operation's own bucket-absent refusal is what answers such a request,
/// whatever account the header names. It is an ARGUMENT rather than something read here,
/// because the handler is what knows which bucket its request addressed.
///
/// One place, so the guard is the same answer on every operation that carries the header. The
/// malformed half is also what the request boundary refuses for every operation of this
/// service ([`super::expected_bucket_owner`]), from this same reading.
pub fn expected_bucket_owner_refusal<E>(
    bucket_resolves: bool,
    expected: Option<&str>,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    let supplied = expected?;
    if !crate::state::is_account_id(supplied) {
        return Some(crate::scaffolded::Scaffolded::unmodeled(
            crate::state::INVALID_BUCKET_OWNER_CODE,
            crate::state::INVALID_BUCKET_OWNER_STATUS,
            crate::state::invalid_bucket_owner_message(supplied),
        ));
    }
    names_another_bucket_owner(bucket_resolves, expected).then(|| {
        crate::scaffolded::Scaffolded::unmodeled(
            ACCESS_DENIED_CODE,
            ACCESS_DENIED_STATUS,
            ACCESS_DENIED_MESSAGE,
        )
    })
}

/// Whether `value` COULD be the account id of a bucket a request reads FROM: an account id
/// carries twelve characters ([`crate::state::ACCOUNT_ID_DIGITS`], counted the way
/// [`crate::state::is_account_id`] counts them so "one character short" means the same thing
/// for both headers), and that length is the whole of what the copies' SOURCE-owner assertion
/// asks of the value's form.
///
/// That assertion is about ANOTHER account's bucket, so it fails CLOSED: a value that could be
/// an account id is carried on to the ownership comparison
/// ([`names_another_owner_of_a_resolved_bucket`]) and — when it is not that bucket's owner —
/// refused `AccessDenied`, whatever characters it is spelled with, because a guard that
/// reported the spelling of every value would tell a caller with no access to that bucket
/// which of its guesses at the owner's id were well formed. A value that could not be an
/// account id at all is a malformed PARAMETER, refused for the value the way the addressed
/// bucket's own header is.
///
/// Recorded behaviour: a copy naming a twelve-character source owner that is no account id is
/// answered `AccessDenied`, where the same parameter one character short is answered for the
/// value.
///
/// The ADDRESSED bucket's header is judged by the stricter reading instead
/// ([`expected_bucket_owner_refusal`]): that id is compared against an owner this emulator
/// holds, and a value made of anything but an account id's own digits is reported as the
/// malformed parameter it is.
#[must_use]
pub fn could_be_an_account_id(value: &str) -> bool {
    value.len() == crate::state::ACCOUNT_ID_DIGITS
}

/// Whether `expected` names an account OTHER than the owner of the bucket a request
/// addresses — the comparison the confused-deputy guard of every operation carrying
/// `x-amz-expected-bucket-owner` makes, and the one place it is made.
///
/// Taken only for a bucket this emulator HOLDS, which `bucket_resolves` states. A bucket has
/// an owner once it exists, so the existence of the bucket a request addresses is settled
/// first and the owner is compared afterwards: a request naming a bucket that is not there is
/// answered about that absence by the operation it addressed — the bucket-absent refusal that
/// operation words — rather than about who owns a bucket there is none of, which is what
/// keeps the error class a statement about the bucket instead of a function of the header's
/// value.
///
/// This emulator serves ONE account, so the owner of every bucket it holds is
/// [`::engine::emulator_account_id`], and any other value the header carries names an owner
/// no bucket here has.
#[must_use]
pub fn names_another_bucket_owner(bucket_resolves: bool, expected: Option<&str>) -> bool {
    bucket_resolves && names_another_owner_of_a_resolved_bucket(expected)
}

/// The same comparison, for a bucket the caller has ALREADY resolved: the SOURCE of a copy,
/// which `x-amz-copy-source` names and `ExpectedSourceBucketOwner` states the expected owner
/// of.
///
/// Whether `expected` names an account other than that bucket's owner — the comparison
/// [`names_another_bucket_owner`] makes for the bucket a request ADDRESSES, asked here of a
/// bucket the handler already holds, so the existence that bucket's own refusal settles is
/// what orders the two questions. This emulator serves ONE account, so the owner of every
/// bucket it holds is [`::engine::emulator_account_id`].
#[must_use]
pub fn names_another_owner_of_a_resolved_bucket(expected: Option<&str>) -> bool {
    expected.is_some_and(|expected| expected != ::engine::emulator_account_id())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two published lists differ by exactly the caller's keys: the full list is what a
    /// decision that resolved the signing identity publishes, and the caller-free one is that
    /// list without the keys only such a decision can answer.
    #[test]
    fn the_two_published_lists_differ_by_the_caller_keys() {
        for key in CALLER_FREE_CONDITION_KEYS {
            assert!(
                PUBLISHED_CONDITION_KEYS.contains(key),
                "case {key:?}: expected every caller-free key to be published by the full \
                 gate too, got none"
            );
        }
        for key in CALLER_CONDITION_KEYS {
            assert!(
                PUBLISHED_CONDITION_KEYS.contains(key) && !CALLER_FREE_CONDITION_KEYS.contains(key),
                "case {key:?}: expected a caller key to be published only where the caller \
                 is resolved, got caller_free={}",
                CALLER_FREE_CONDITION_KEYS.contains(key)
            );
        }
        let difference = PUBLISHED_CONDITION_KEYS.len() - CALLER_FREE_CONDITION_KEYS.len();
        assert_eq!(
            difference,
            CALLER_CONDITION_KEYS.len(),
            "case \"the two lists\": expected them to differ by the {} caller key(s), got \
             {difference}",
            CALLER_CONDITION_KEYS.len()
        );
    }

    /// A clause over who the CALLER is stays undecided on the bucket-policy-only decision,
    /// which never resolved the signing identity: neither a deny that names this service's
    /// stand-in principal nor one that excludes it may refuse the call there.
    #[test]
    fn a_principal_clause_is_undecided_without_a_resolved_caller() {
        let caller = caller_principal_arn();
        let documents: &[(&str, String)] = &[
            (
                "a deny naming the stand-in principal",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                     \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
                     \"Resource\":\"arn:aws:s3:::subject/*\",\"Condition\":\
                     {{\"StringEquals\":{{\"aws:PrincipalArn\":\"{caller}\"}}}}}}]}}"
                ),
            ),
            (
                "a deny over every principal but one",
                "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Deny\",\
                 \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
                 \"Resource\":\"arn:aws:s3:::subject/*\",\"Condition\":\
                 {\"StringNotEquals\":{\"aws:PrincipalArn\":\
                 \"arn:aws:iam::000000000000:role/publisher\"}}}]}"
                    .to_string(),
            ),
        ];
        for (case, document) in documents {
            let denial = policy_denial(
                Some(document),
                "s3:PutObject",
                "arn:aws:s3:::subject/reports/held.csv",
                &read_conditions(),
            );
            assert_eq!(
                denial, None,
                "case {case:?}: expected the clause to stay undecided where the caller is not \
                 resolved, got {denial:?}"
            );
        }
    }

    /// The account owning the resource IS answered on that same decision, so a deny scoped to
    /// it refuses — which is what makes a bucket policy written over the owner enforceable.
    #[test]
    fn the_resource_account_is_answered_without_a_resolved_caller() {
        let document = format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
             \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
             \"Resource\":\"arn:aws:s3:::subject/*\",\"Condition\":\
             {{\"StringEquals\":{{\"aws:ResourceAccount\":\"{}\"}}}}}}]}}",
            ::engine::emulator_account_id()
        );
        let denial = policy_denial(
            Some(&document),
            "s3:PutObject",
            "arn:aws:s3:::subject/reports/held.csv",
            &read_conditions(),
        );
        assert!(
            denial.is_some(),
            "case \"a deny scoped to the resource's owning account\": expected the refusal, got \
             {denial:?}"
        );
    }

    /// A document denying `s3:PutObject` to everyone unless the write names the encryption
    /// algorithm `required`, which is how a bucket makes encryption mandatory.
    fn deny_unencrypted(required: &str) -> String {
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
             \"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
             \"Resource\":\"arn:aws:s3:::subject/*\",\"Condition\":\
             {{\"StringNotEquals\":{{\"s3:x-amz-server-side-encryption\":\"{required}\"}}}}}}]}}"
        )
    }

    /// The clause a policy that requires the header's PRESENCE is written as instead.
    const DENY_WITHOUT_THE_HEADER: &str = "{\"Version\":\"2012-10-17\",\"Statement\":\
         [{\"Effect\":\"Deny\",\"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
         \"Resource\":\"arn:aws:s3:::subject/*\",\"Condition\":\
         {\"Null\":{\"s3:x-amz-server-side-encryption\":\"true\"}}}]}";

    /// A condition over a key this service does not answer leaves the deny undecided.
    const DENY_ON_AN_UNMODELLED_KEY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":\
         [{\"Effect\":\"Deny\",\"Principal\":\"*\",\"Action\":\"s3:PutObject\",\
         \"Resource\":\"arn:aws:s3:::subject/*\",\"Condition\":\
         {\"StringEquals\":{\"s3:ExistingObjectTag/stage\":\"production\"}}}]}";

    /// The write's own members decide a clause written over them: the rows differ along which
    /// algorithm the write names (none, the required one, another one) and which form the
    /// clause takes (a negated comparison, an existence test, a key nothing here answers).
    #[test]
    fn a_clause_over_a_request_header_is_decided_by_that_header() {
        let rows: [(&str, String, Option<&str>, bool); 7] = [
            (
                "no encryption header against a policy requiring aws:kms",
                deny_unencrypted("aws:kms"),
                None,
                true,
            ),
            (
                "the required algorithm",
                deny_unencrypted("aws:kms"),
                Some("aws:kms"),
                false,
            ),
            (
                "another algorithm than the required one",
                deny_unencrypted("aws:kms"),
                Some("AES256"),
                true,
            ),
            (
                "no encryption header against a policy requiring AES256",
                deny_unencrypted("AES256"),
                None,
                true,
            ),
            (
                "the required AES256",
                deny_unencrypted("AES256"),
                Some("AES256"),
                false,
            ),
            (
                "no encryption header against a policy requiring its presence",
                DENY_WITHOUT_THE_HEADER.to_string(),
                None,
                true,
            ),
            (
                "a deny over a condition key this service does not answer",
                DENY_ON_AN_UNMODELLED_KEY.to_string(),
                None,
                false,
            ),
        ];
        for (case, policy, algorithm, refused) in rows {
            let context = ObjectWriteContext {
                server_side_encryption: algorithm,
                ..ObjectWriteContext::default()
            };
            let denial = policy_denial(
                Some(&policy),
                "s3:PutObject",
                "arn:aws:s3:::subject/reports/held.csv",
                &context.conditions(),
            );
            assert_eq!(
                denial.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {denial:?}"
            );
        }
    }

    /// The guard tells a MALFORMED expected-owner value from a well-formed id that is not the
    /// owner: the rows differ along the form of the value and whose account it names.
    #[test]
    fn the_expected_bucket_owner_guard_separates_a_bad_value_from_a_foreign_owner() {
        let owner = ::engine::emulator_account_id().to_string();
        /// The answer one row expects: the code and status, or nothing at all.
        type Expected = Option<(&'static str, u16)>;
        // (case, the value the request names, the code and status expected, if any)
        let rows: [(&str, Option<&str>, Expected); 7] = [
            ("no account named at all", None, None),
            ("the account this emulator serves", Some(&owner), None),
            (
                "another account of the same shape",
                Some("123456789012"),
                Some((crate::state::ACCESS_DENIED_CODE, crate::state::ACCESS_DENIED_STATUS)),
            ),
            (
                "a value that is no account id",
                Some("not-an-account"),
                Some((
                    crate::state::INVALID_BUCKET_OWNER_CODE,
                    crate::state::INVALID_BUCKET_OWNER_STATUS,
                )),
            ),
            (
                "an account id one digit short",
                Some("12345678901"),
                Some((
                    crate::state::INVALID_BUCKET_OWNER_CODE,
                    crate::state::INVALID_BUCKET_OWNER_STATUS,
                )),
            ),
            (
                "an ARN pasted where an account id belongs",
                Some("arn:aws:iam::123456789012:root"),
                Some((
                    crate::state::INVALID_BUCKET_OWNER_CODE,
                    crate::state::INVALID_BUCKET_OWNER_STATUS,
                )),
            ),
            (
                "the parameter left empty",
                Some(""),
                Some((
                    crate::state::INVALID_BUCKET_OWNER_CODE,
                    crate::state::INVALID_BUCKET_OWNER_STATUS,
                )),
            ),
        ];
        for (case, expected, refused) in rows {
            let answered = match expected_bucket_owner_refusal::<()>(true, expected) {
                None => None,
                Some(crate::scaffolded::Scaffolded::Unmodeled(refusal)) => {
                    Some((refusal.code, refusal.status, refusal.message))
                }
                other => panic!("case {case:?}: expected an unmodelled refusal, got {other:?}"),
            };
            assert_eq!(
                answered
                    .as_ref()
                    .map(|(code, status, _)| (*code, *status)),
                refused,
                "case {case:?}: expected {refused:?}, got {answered:?}"
            );
            // And the same value, for a bucket this emulator does NOT hold: the MALFORMED
            // refusal still stands — it is a statement about the request's own value — while
            // the ownership comparison is not made at all, so the operation's own
            // bucket-absent refusal is what answers the request.
            let absent = match expected_bucket_owner_refusal::<()>(false, expected) {
                None => None,
                Some(crate::scaffolded::Scaffolded::Unmodeled(refusal)) => {
                    Some((refusal.code, refusal.status))
                }
                other => panic!("case {case:?}: expected an unmodelled refusal, got {other:?}"),
            };
            let malformed_only = refused.filter(|(code, _)| {
                *code == crate::state::INVALID_BUCKET_OWNER_CODE
            });
            assert_eq!(
                absent, malformed_only,
                "case {case:?}: for a bucket that does not resolve, expected \
                 {malformed_only:?}, got {absent:?}"
            );
            // A malformed value is quoted back, so the caller sees which text was refused.
            if let (Some(supplied), Some((code, _, message))) = (expected, answered.as_ref()) {
                if *code == crate::state::INVALID_BUCKET_OWNER_CODE {
                    assert!(
                        message.ends_with(&format!("[{supplied}]")),
                        "case {case:?}: expected the message to name the rejected value, got \
                         {message:?}"
                    );
                }
            }
        }
    }
}
