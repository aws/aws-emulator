// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Six opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name, which this
//!   service widens to the two names ONE awsJson endpoint answers on (see the method).
//!   Edit it for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — EDITED HERE: the key and the handler stay the generated
//!   table's, but each operation is served AUDITED, so every call it serves is recorded in
//!   the account's event history where CloudTrail's `LookupEvents` reports it (see
//!   [`management_events`]) — and, inside that, through [`WithSubmittedValues`], so a
//!   request refused before the handler runs states the COLLECTION the caller submitted,
//!   which the framework's walk can only summarise as `<n> items` — and through
//!   [`representable_integers::WithRepresentableIntegers`], so a body number past what a
//!   member's modelled integral type can carry is read at that type's limit where the model
//!   bounds it nowhere — and through
//!   [`BehindWebAcl`], so a request to a pool with a WAFv2 web ACL associated is decided
//!   by that web ACL before the operation serves it — and through
//!   [`iam_authorization::IamAuthorized`], so an operation the model requires a signature
//!   for is served only to a caller IAM allows to perform it — and, outermost, through
//!   [`service_common::query_error_envelope::RequestIdReportingOperation::header`], so every
//!   response an operation produced names
//!   the request it answers (see "Naming the request a response answers").
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired. This
//!   service answers four such requests itself: a GET of a pool's
//!   `/<UserPoolId>/.well-known/jwks.json`, the public key set its tokens are
//!   verified against, a GET of its
//!   `/<UserPoolId>/.well-known/openid-configuration`, the OpenID Connect
//!   discovery document naming its endpoints, a GET of a level's
//!   `/<UserPoolId>/<ClientId>/assets/login_logo.png`, the classic hosted UI logo
//!   image `SetUICustomization` stored, and a GET of a level's
//!   `/<UserPoolId>/<ClientId>/<CSSVersion>/assets/CSS/custom-css.css`, the
//!   stylesheet it stored — none of which the Smithy model describes. Each of those four is
//!   a READ that AWS itself serves anonymously, carrying only public values. Beside them it
//!   answers the OAuth2 endpoints of a pool's hosted authorization server — its token,
//!   user-info and revocation endpoints, which the pool's own discovery document announces
//!   ([`oauth2`]) — plus the CORS preflight a browser sends before any call to this API.
//!
//!   WHICH requests belong here is decided by WHO the caller is, not by whether the request
//!   writes. This seam serves the requests whose caller is not a SigV4 principal at all: an
//!   anonymous browser or verifier for the four documents, and for the OAuth2 endpoints a
//!   client that authenticates with the credential the OAuth2 specifications define for them
//!   rather than with SigV4 — the app client's own secret, presented `client_secret_basic`
//!   or `client_secret_post` (RFC 6749 §2.3.1), at the token and revocation endpoints, and
//!   the bearer access token (RFC 6750 §2.1) at the user-info endpoint. Each of those
//!   credentials is REQUIRED and verified by [`oauth2`] before it answers anything: a
//!   request presenting none, or one this pool does not accept, is refused `401
//!   invalid_client` or `401 invalid_token` with the `WWW-Authenticate` challenge of the
//!   scheme it had to present (`tests/all/oauth2_hosted_endpoints.rs` holds those rows).
//!   Declaring SigV4 for them instead would refuse every OAuth2 client, which presents no
//!   SigV4 signature and never will.
//!
//!   A request a SigV4 principal makes is therefore never served here.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//! - `override_protocol` — EDITED HERE: the model's own `awsJson1_1`, wrapped so that an
//!   ERROR is answered the way this endpoint is recorded answering one — the status every
//!   refusal of the caller carries, and the `x-amzn-errortype` naming its error shape.
//!   See the `error_wire` module for the rule.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! ## Naming the request a response answers
//!
//! Every response AWS sends names the request it answered, in the response header this
//! protocol reports that id in (`x-amzn-RequestId`) — on a success exactly as on a
//! failure, which is what an SDK surfaces for the call and what a client correlating a
//! call with a record of it joins on. It is a property of the RESPONSE rather than of any
//! modelled shape: no output and no error shape of this model declares it, so no handler
//! can set it, and the framework's `awsJson1_1` renderers do not write it.
//!
//! The rule is not restated here: `service_common::query_error_envelope` owns it for every
//! emulated service, and this file only chooses the report this protocol takes (the header
//! alone — `awsJson1_1` has no envelope element for the id) and wires it at the two layers
//! every response of this service passes through:
//!
//! * [`service_common::query_error_envelope::RequestIdReportingOperation::header`], the
//!   outermost wrapper of each row of the
//!   table `override_operation` serves from, which covers a success, a modelled error, the
//!   web ACL's and the IAM gate's own refusals, and a constraint refusal raised while that
//!   operation was being served;
//! * [`RequestIdEnvelopeDefinition::header_only`], the definition wrapper
//!   [`Service::definition`] hands back, which covers a response NO operation produced: a
//!   routing failure, a transport failure detected up front, and a pre-dispatch
//!   authentication refusal (whose CLASS, where the request presented no credential at all,
//!   is [`unsigned_request`]'s).
//!
//! Nothing else about a response changes: the status, the other headers and every byte of
//! the body stay as the renderer wrote them.
//!
//! ## What an answer tells a BROWSER
//!
//! This API is addressed straight from a web page — the sign-in surface is `@optionalAuth`
//! with no auth scheme, because a client has no credentials until it has signed in — and a
//! browser hands a cross-origin answer to the page that asked only when the ANSWER states
//! `Access-Control-Allow-Origin`, and lets it read a response header only when that header is
//! named in `Access-Control-Expose-Headers`. So the two terms this endpoint's preflight
//! promises ([`cors_preflight`]) are stated on every answer to a call a browser made, the
//! refusal as much as the success. The rule is [`browser_answers`]'s, wired at the same two
//! layers as the report above: [`browser_answers::AnsweringABrowser`] round each row of the
//! table, and [`browser_answers::SharedWithEveryOrigin`] round the definition. Beside it,
//! [`error_wire::NamingTheErrorShape`] names the error shape of a failure the FRAMEWORK
//! rendered in the header a client resolves one from, which is the only place a page can read
//! a refusal's class at all.
//!
//! ## The usage this service meters its own calls into
//!
//! An account's API usage is published in the reserved `AWS/Usage` namespace, and a user
//! pool's API is metered there by CATEGORY: the combined calls of each category of
//! operations, which is the series the account's own request-rate limit for that category is
//! measured on. The count is owed by every answer, whichever layer built it, so it is taken
//! by [`api_usage::Metered`] — one wrapper round each row of the table every request is
//! served from — rather than by any one handler, and the series it lands in belongs to
//! [`crate::state::api_usage`].

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use aws_smithy_schema_server::ProtocolError;
// The shared naming of the two documents every OIDC issuer this emulator serves publishes,
// which this service's own well-known routes answer with.
use service_common::openid_discovery::WellKnownDocument;
use service_common::query_error_envelope::RequestIdEnvelopeDefinition;
use service_common::submitted_collections::{in_hashed_entry_order, quoting_submitted_maps};
// The ASCII sets the engine Amazon Cognito validates with means by the shorthand classes of a
// modelled `@pattern`, which the framework's boundary reads as the far wider Unicode ones.
use service_common::unapplied_patterns::violations_outside_the_ascii_shorthand_classes;
use service_common::validation::{
    quoted_echo_up_to, refusing_violations_with_declared_echoes_quoting_up_to,
    submitted_request_leaves, unanchored, SubmittedEcho, MAX_VIOLATIONS,
};
use service_common::validation_message::{
    blob_byte_count, envelope_over, in_hashed_enum_order, in_stated_enum_order,
    quoting_the_submitted_collection, quoting_the_whole_submitted_value,
};
use smithy_server_runtime::{
    http, BoxFuture, DeserializableStruct, ErasedOperation, ErasedServiceDefinition, Operation,
    OperationContext, OperationError, OperationRoutingTable, Refusal, Refused, ServerHttpProtocol,
    Service,
};
use std::sync::Arc;

/// How this service answers an ERROR on the wire: the status a refusal of the caller
/// carries, and the header naming the error shape it refused with. Private: it is reached
/// through `override_protocol` and the refusal tail below, not by a caller.
mod error_wire;

/// The WAFv2 web ACL in front of a user pool, which decides the pool's API operations
/// before the operation serves them ([`BehindWebAcl`]).
mod web_acl;

/// The PATH a request addresses, read the one way the seams below read it
/// ([`request_path::of`]).
mod request_path;

/// A constraint one of a COLLECTION's own elements or values broke, stated at the
/// collection member with that shape's whole declared set
/// ([`collection_constraints::stated_clauses`]).
mod collection_constraints;

/// The `@length` a map's KEY SHAPE declares, which no walk ahead of an operation reports,
/// applied in front of every operation carrying such a map
/// ([`map_key_bounds::stated_refusal`]).
mod map_key_bounds;

/// The `@pattern` expression and the enumerated value SET Amazon Cognito publishes for one
/// member of one operation, where either is not the text this model declares
/// ([`published_constraints`]).
mod published_constraints;

/// The class Amazon Cognito holds a pool's INVITE MESSAGE template to, which this model
/// declares no `@pattern` for ([`invite_message_template::refused_invite_messages`]).
mod invite_message_template;

/// The ORDER one refusal states its clauses in: the clauses about one member, which this
/// endpoint states per operation and member, and the members themselves, whose clauses that
/// state a value lead ([`clause_order::in_recorded_clause_order`]).
mod clause_order;

/// How a request's integer members are read: at a value the member's modelled integral type
/// can represent, where the model declares no bound in that direction
/// ([`representable_integers::WithRepresentableIntegers`]).
mod representable_integers;

/// The CORS PREFLIGHT this endpoint answers a browser with, which is the request that
/// precedes every call a web page makes to this API ([`cors_preflight::answer`]).
mod cors_preflight;

/// The terms the ANSWER to such a call carries, so the page that asked may read it —
/// on the refusal as much as on the success ([`browser_answers::answering`]).
mod browser_answers;

/// The OAuth2 endpoints a pool's DOMAIN serves — its token, user-info and revocation
/// endpoints — which the pool's own discovery document announces ([`oauth2::answer`]).
mod oauth2;

/// The BROWSER-facing endpoints the same domain serves — its authorization endpoint, its
/// managed sign-in pages, its sign-out endpoint and its error page — which the same document
/// announces ([`hosted_ui::answer`]).
mod hosted_ui;

/// Where the CSV upload target of a user import job is served — the OBJECT STORE this
/// emulator serves, not this endpoint — and the claim boundary that keeps it there
/// ([`user_import_csv`]).
mod user_import_csv;

/// What the STORED user pool a request names decides about it before the operation runs:
/// whether the Region the request reached holds that pool, and whether the pool accepts
/// the write this call would make
/// ([`region_scope::AsTheAddressedPoolStands`]).
mod region_scope;

/// Whether an outstanding point-in-time recovery of a user pool PAUSES the write a call
/// would make, which the gate above asks of the pool it has already resolved
/// ([`recovery_write_pause::refusal_from`]).
mod recovery_write_pause;

/// Whether IAM lets a request perform the action it names, which is decided in front of
/// every operation the model requires a SigV4 signature for
/// ([`iam_authorization::IamAuthorized`]).
pub mod iam_authorization;

/// How this endpoint words the refusal of a request that presented NO credential at all to
/// an operation the model requires one for ([`unsigned_request`]).
pub mod unsigned_request;

/// This front door's AUDIT leg: every call it serves is a management event of this service,
/// recorded in the account's event history where CloudTrail's `LookupEvents` reads it. The
/// table every request is served from is built there ([`management_events::audited_table`]).
pub mod management_events;

/// The layer that counts every call this service answers into the API usage of the account
/// ([`crate::state::api_usage`]).
pub mod api_usage;

/// The layer that places the users of a started user import job once the clock has made
/// that job's import due ([`due_user_imports::AfterDueUserImports`]).
pub mod due_user_imports;

/// The error code Amazon Cognito answers a bad parameter with, and the code this service
/// gives a refusal the framework made before any handler ran. Restated beside the message
/// it travels with, because a chosen [`Refused`] replaces the code and the message
/// TOGETHER and a client branches on the code.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The operation a refusal the FRAMEWORK made names, where it names none: the refusal seam
/// ([`EmulatedService::override_refusal`]) is handed the violations alone, so a rendering
/// that is one operation's own ([`published_constraints`]) cannot be read there and the
/// modelled text stands, and the clause order is the one every member that states no order of
/// its own takes ([`clause_order`]).
///
/// Every refusal of a request this protocol could read is stated by [`WithSubmittedValues`],
/// which does know the operation it wraps, so what reaches that seam is a body the codec
/// could not open at all — for which no member of any operation has been resolved.
const REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED: &str = "";

/// The error code Amazon Cognito answers a request past a QUOTA of the resource it works on
/// with, as against a parameter it cannot read: "this exception is thrown when a user
/// exceeds the limit for a requested Amazon Web Services resource"
/// (`LimitExceededException` in this service's model). A number of entries past what a user
/// pool admits is a request for more of the pool than the pool holds, not a value outside a
/// form, so the sentence that names the limit travels under this code
/// ([`scope_quota_sentence`]).
const LIMIT_EXCEEDED_EXCEPTION: &str = "LimitExceededException";

/// The operation whose request past the app-client scope quota is reported AS a quota: the
/// create, which asks the pool for a NEW app client carrying more allowed scopes than the
/// pool admits. The update changes a client the pool already holds, and Amazon Cognito
/// reports the same sentence there as a bad parameter, so the code follows the operation
/// while the sentence does not ([`scope_quota_code`]).
const SCOPE_QUOTA_REPORTED_AS_A_QUOTA: &str = "CreateUserPoolClient";

/// The error code the app-client scope-quota sentence travels under on `operation`.
fn scope_quota_code(operation: &str) -> &'static str {
    if operation == SCOPE_QUOTA_REPORTED_AS_A_QUOTA {
        LIMIT_EXCEEDED_EXCEPTION
    } else {
        INVALID_PARAMETER_EXCEPTION
    }
}

/// The member POSITIONS the echo-collecting walk may visit for one request of this
/// service, stated from this model rather than taken from the shared default (256).
///
/// A COLLECTION is quoted in a clause only when every one of its elements was walked, so
/// the ceiling has to cover this model's largest collection one element PAST its bound.
/// The largest collection of STRUCTURES is `SchemaAttributesListType` (`@length` max 50)
/// over `SchemaAttributeType`, whose members bottom out in nine leaf positions (five
/// scalars plus the two of each attribute-constraints structure): 51 x 9 = 459. The
/// largest collection of SCALARS is a risk configuration's IP ranges
/// (`BlockedIPRangeListType` / `SkippedIPRangeListType`, max 200): 201. This covers both,
/// with room for the other members of the request carrying it. Past it the framework's own
/// count summary stands, which is the fail-safe direction.
const MAX_ECHO_POSITIONS: usize = 512;

/// The largest `@length` maximum any member of this model declares: `CSSType` and
/// `ImageFileType` (`smithy_query(query="shape",shape="CSSType")`).
const LARGEST_DECLARED_LENGTH: usize = 131_072;

/// The largest single value one clause of this service quotes.
///
/// An Amazon Cognito constraint clause quotes the value the request carried, and a value
/// that BREAKS a declared maximum is longer than that maximum — so a ceiling able to quote
/// the refusal of this model's largest member has to sit above
/// [`LARGEST_DECLARED_LENGTH`]. Twice it, so a value a little past the largest member's
/// bound is quoted whole while one clause can never carry request-sized content: a MODEL
/// constant rather than a request-sized one. Past it the framework's own elided rendering
/// stands, which is the fail-safe direction.
pub(crate) const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// The validation path of the `Domain` member every operation that names a user pool's
/// hosted domain binds (`smithy_query(query="operation",operation="CreateUserPoolDomain")`),
/// as the framework spells a member path.
const DOMAIN_MEMBER_PATH: &str = "domain";

/// The operations that address a user pool's hosted domain BY ITS NAME: the create that asks
/// for one, the update that re-points it, the delete that gives it up and the read that
/// reports it. Each binds the `Domain` member, and each may be given the fully-qualified name
/// of a CUSTOM domain — "for custom domains, this is the fully-qualified domain name, such as
/// auth.example.com" (`CreateUserPoolDomain.Domain` in this service's model) — which the
/// PREFIX form the model's pattern states admits nowhere, so the pattern is not what decides
/// such a request ([`served_despite`]): the create, which asks the pool FOR a name, judges it
/// against the form of the kind of domain the request asks for
/// ([`crate::state::domain_name_form_defect`]), while the operations that address a domain
/// the pool already has resolve the name and answer with their own lookup.
const DOMAIN_ADDRESSING_OPERATIONS: [&str; 4] = [
    "CreateUserPoolDomain",
    "UpdateUserPoolDomain",
    "DeleteUserPoolDomain",
    "DescribeUserPoolDomain",
];

/// The machine-to-machine grant, whose request PRESENTS a credential to be verified
/// (`smithy_query(query="operation",operation="GetClientToken")`): see [`served_despite`].
const GET_CLIENT_TOKEN: &str = "GetClientToken";

/// The validation path of the `Secret` member that grant presents its app client's secret
/// in, as the framework spells a member path.
const SECRET_MEMBER_PATH: &str = "secret";

/// The validation path of the `Scopes` member that grant asks for its scopes in, as the
/// framework spells a member path: see [`served_despite`].
const SCOPES_MEMBER_PATH: &str = "scopes";

/// The app-client listing, whose page size Amazon Cognito does not hold to the minimum its
/// own model declares (`smithy_query(query="operation",operation="ListUserPoolClients")`
/// puts `MaxResults` in `@range` 1..60): see [`served_despite`].
const LIST_USER_POOL_CLIENTS: &str = "ListUserPoolClients";

/// The validation path of the `MaxResults` member a listing's page size is asked for in, as
/// the framework spells a member path.
const MAX_RESULTS_MEMBER_PATH: &str = "maxResults";

/// The validation path of the `UserPoolId` member every operation that works ON a stored
/// user pool binds (`smithy_query(query="operation",operation="DescribeUserPoolClient")`
/// puts it in `UserPoolIdType`, `@required`), as the framework spells a member path.
const USER_POOL_ID_MEMBER_PATH: &str = "userPoolId";

/// That same member as the MODEL names it, which is how the sentence answered for a request
/// carrying no pool to address names it ([`absent_user_pool_id_sentence`]). Held beside the
/// path it is cased from, and checked against the model by this file's own test.
const USER_POOL_ID_MEMBER: &str = "UserPoolId";

/// The operations that UPDATE the attributes of a user the pool already holds, as against
/// the registrations that submit a new account's attributes: the administrative write and
/// the self-service one
/// (`smithy_query(query="operation",operation="AdminUpdateUserAttributes,UpdateUserAttributes")`,
/// both carrying `UserAttributes` as an `AttributeListType`). Amazon Cognito states the
/// ceiling on an attribute VALUE in its own per-attribute sentence at that stage, which the
/// handler builds from the attribute the request named
/// ([`crate::state::attribute_value_too_long_message`]), so a value past the modelled
/// maximum is served through to the handler rather than refused by the constraint walk (see
/// [`served_despite`]).
const ATTRIBUTE_UPDATE_OPERATIONS: [&str; 2] =
    ["AdminUpdateUserAttributes", "UpdateUserAttributes"];

/// The validation path of the `UserAttributes` member those operations submit the
/// name/value pairs in, as the framework spells a member path.
const USER_ATTRIBUTES_MEMBER_PATH: &str = "userAttributes";

/// The validation path segment of the `Value` member of one `AttributeType` entry of that
/// list (`smithy_query(query="shape",shape="AttributeType")`: `Value` targets
/// `AttributeValueType`, `@length` max 2048), as the framework spells a member path.
const ATTRIBUTE_VALUE_MEMBER_PATH: &str = "value";

/// The validation path segment of the `Name` member beside it, which is the attribute a
/// submitted pair is a value OF ([`attribute_value_ceiling_sentence`] names it), as the
/// framework spells a member path.
const ATTRIBUTE_NAME_MEMBER_PATH: &str = "name";

/// The validation path of the `AllowedOAuthScopes` member the two app-client writes submit
/// an app client's allowed OAuth scopes in, as the framework spells a member path: see
/// [`scope_quota_sentence`].
const ALLOWED_OAUTH_SCOPES_MEMBER_PATH: &str = "allowedOAuthScopes";

/// The operations that collect `ValidationData` — the administrative create and the
/// self-service registration
/// (`smithy_query(query="operation",operation="AdminCreateUser,SignUp")`, both carrying it as
/// an `AttributeListType`): see [`served_despite`].
const VALIDATION_DATA_OPERATIONS: [&str; 2] = ["AdminCreateUser", "SignUp"];

/// The validation path of the `ValidationData` member those operations submit the
/// trigger's name/value pairs in, as the framework spells a member path.
const VALIDATION_DATA_MEMBER_PATH: &str = "validationData";

/// The operation that gives an app client one more client secret
/// (`smithy_query(query="operation",operation="AddUserPoolClientSecret")`): see
/// [`served_despite`].
const ADD_USER_POOL_CLIENT_SECRET: &str = "AddUserPoolClientSecret";

/// The validation path of the `ClientSecret` member that create carries the secret value to
/// store in, as the framework spells a member path.
const CLIENT_SECRET_MEMBER_PATH: &str = "clientSecret";

/// The operations that address a user pool BY ITS ARN alone: the two tag writers and the
/// tag reader
/// (`smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource")`,
/// each carrying `ResourceArn` as an `ArnType`). Amazon Cognito reads that value as a
/// user-pool ARN itself and reports a value it cannot read one out of as the invalid
/// user-pool ARN it is ([`crate::state::invalid_user_pool_arn_message`]), so a submitted
/// value outside the member's declared EXPRESSION, and one under its minimum length, are
/// served through to the handler (see [`served_despite`]).
const TAGGING_OPERATIONS: [&str; 3] = ["TagResource", "UntagResource", "ListTagsForResource"];

/// The validation path of the `ResourceArn` member those operations name the pool in, as the
/// framework spells a member path.
const RESOURCE_ARN_MEMBER_PATH: &str = "resourceArn";

/// The operations that carry a pool's `EmailConfiguration`
/// (`smithy_query(query="operation",operation="CreateUserPool,UpdateUserPool")`, each
/// carrying `EmailConfiguration` as an `EmailConfigurationType`). Amazon Cognito reads
/// that structure's `SourceArn` as the Amazon SES identity it names and judges the Region
/// that identity lives in ([`crate::state::email_sender_region_refusal`]), so a submitted
/// value outside the member's declared EXPRESSION is served through to the handler (see
/// [`served_despite`]).
const POOL_EMAIL_CONFIGURATION_OPERATIONS: [&str; 2] = ["CreateUserPool", "UpdateUserPool"];

/// The validation path of the member those operations name the pool's Amazon SES sender in,
/// as the framework spells a nested member path.
const EMAIL_SOURCE_ARN_MEMBER_PATH: &str = "emailConfiguration.sourceArn";

/// The operations that carry a pool's `KeyConfiguration`
/// (`smithy_query(query="operation",operation="CreateUserPool,UpdateUserPool")`, each carrying
/// `KeyConfiguration` as a `KeyConfigurationType`). Amazon Cognito RESOLVES the key its
/// `KmsKeyArn` names against the key service and reports what that lookup found
/// ([`crate::state::pool_encryption_key`]), so a submitted value under the member's declared
/// minimum that reads as an ARN is served through to that lookup (see [`served_despite`]).
const POOL_KEY_CONFIGURATION_OPERATIONS: [&str; 2] = ["CreateUserPool", "UpdateUserPool"];

/// The validation path of the member those operations name the pool's customer managed key in,
/// as the framework spells a nested member path.
const KMS_KEY_ARN_MEMBER_PATH: &str = "keyConfiguration.kmsKeyArn";

/// One identifier member of one operation that Amazon Cognito RESOLVES against its stored
/// resources rather than holding to the form the member's shape declares: see
/// [`resolved_rather_than_refused`].
#[derive(Debug)]
struct ResolvedIdentifier {
    /// The operation, as the framework names one.
    operation: &'static str,
    /// The validation path of the member, as the framework spells one.
    member: &'static str,
}

/// The identifier members this API resolves rather than refuses, each with the operation it
/// is resolved on.
///
/// Keyed by the operation AND the member, like the expressions one operation publishes
/// ([`published_constraints`]), because this API's validation layer is per operation: the
/// SAME member name is held to its declared form on one operation and resolved on another,
/// so neither the member nor the operation alone can express a row, and every member of
/// every other operation keeps the constraint report it earned before.
///
/// The rows are the `UserPoolId` of the operations that address an app client INSIDE a named
/// pool — the three writes and the read of an app client, the two operations that work on its
/// secrets, and the branding create and read that address it
/// (`smithy_query(query="operation",operation="CreateManagedLoginBranding,DeleteUserPoolClient,\
/// DeleteUserPoolClientSecret,DescribeManagedLoginBrandingByClient,DescribeUserPoolClient,\
/// ListUserPoolClientSecrets,UpdateUserPoolClient")`, each modelling
/// `ResourceNotFoundException`). Such a request is addressed by the PAIR, and a pool id
/// outside the form `UserPoolIdType` declares is recorded failing that pair's lookup rather
/// than refusing the request.
///
/// A `ClientId` of those operations is NOT here: this API publishes a wider EXPRESSION for
/// that member on them ([`published_constraints`]), which is what admits a value the
/// modelled text refuses, and a value outside the published text is refused for its form.
const IDENTIFIERS_RESOLVED_BY_OPERATION: &[ResolvedIdentifier] = &[
    ResolvedIdentifier {
        operation: "CreateManagedLoginBranding",
        member: USER_POOL_ID_MEMBER_PATH,
    },
    ResolvedIdentifier {
        operation: "DeleteUserPoolClient",
        member: USER_POOL_ID_MEMBER_PATH,
    },
    ResolvedIdentifier {
        operation: "DeleteUserPoolClientSecret",
        member: USER_POOL_ID_MEMBER_PATH,
    },
    ResolvedIdentifier {
        operation: "DescribeManagedLoginBrandingByClient",
        member: USER_POOL_ID_MEMBER_PATH,
    },
    ResolvedIdentifier {
        operation: "DescribeUserPoolClient",
        member: USER_POOL_ID_MEMBER_PATH,
    },
    ResolvedIdentifier {
        operation: "ListUserPoolClientSecrets",
        member: USER_POOL_ID_MEMBER_PATH,
    },
    ResolvedIdentifier {
        operation: "UpdateUserPoolClient",
        member: USER_POOL_ID_MEMBER_PATH,
    },
];

/// Whether `violation` reports the FORM of an identifier `operation` resolves rather than
/// refuses ([`IDENTIFIERS_RESOLVED_BY_OPERATION`]), which is a request this service serves
/// through to the handler (see [`served_despite`]).
///
/// Two reports are served, and they are the two that say the submitted value is one no
/// stored resource could be named by: the expression it did not match, and the maximum it
/// ran past. A value under the member's MINIMUM — the empty string, which is no identifier
/// either — keeps its clause, because this endpoint is recorded stating that one as the
/// empty value it is; and so does a request that carries no identifier at all, which has no
/// value to resolve.
fn resolved_rather_than_refused(operation: &str, violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::Pattern(_) | ViolationKind::MaxLength(_)
    ) && IDENTIFIERS_RESOLVED_BY_OPERATION
        .iter()
        .any(|resolved| resolved.operation == operation && resolved.member == violation.path)
}

/// The `com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    /// The generated entry, with its three framework-level error renderers wrapped so a
    /// response no operation produced still names the request it answers (see the module
    /// docs), so that a request presenting NO credential at all is refused in the class
    /// AWS names for that one failure ([`unsigned_request`]), so that such a failure names its
    /// error shape in the header a client resolves one from
    /// ([`error_wire::NamingTheErrorShape`]), and so that an answer a BROWSER is waiting for
    /// carries the terms this API is shared under ([`browser_answers`]).
    /// Identity, the protocol and the operations are the generated entry's untouched.
    entry: browser_answers::SharedWithEveryOrigin<
        error_wire::NamingTheErrorShape<
            RequestIdEnvelopeDefinition<
                unsigned_request::MissingCredentialDefinition<crate::ServiceDefinition<Eng>>,
            >,
        >,
    >,
    /// The shared engine, so the non-API routes a user-pool endpoint serves
    /// (the pool's JSON Web Key Set and a level's hosted logo image, see
    /// [`EmulatedService::override_routing_error`]) can be answered from this
    /// service's stored state. Operations reach the engine through the entry
    /// that constructed them, not through this field.
    engine: Arc<Eng>,
    /// The same modelled operations the generated table holds, each served AUDITED — the
    /// call is recorded in the account's event history ([`management_events`]) — and inside
    /// that, wrapped in the layers this service decides a request through. Keyed by the
    /// routing key the protocol resolves — the key the generated table uses — and built from
    /// the SAME shared engine, so a wrapped operation reads and writes the one store and no
    /// served call goes unrecorded.
    audited: OperationRoutingTable,
    /// This service's wire protocol, built ONCE here because `override_protocol` hands
    /// out a borrow of it rather than a new one per request. It is the `awsJson1_1` the
    /// model declares, answering an error the way this endpoint is recorded answering one
    /// (see [`error_wire`]).
    protocol: error_wire::ErrorWireProtocol,
    /// The credential store the OAuth2 plane mints a refresh token from.
    ///
    /// An operation reaches the emulator's credential store through its own
    /// `OperationContext`, which is what mints every credential this service hands a caller.
    /// The grants of a pool's hosted authorization server ([`oauth2`]) are answered at
    /// [`EmulatedService::override_routing_error`] instead — they name no modelled operation,
    /// so the router consults this seam for them and there is no operation context to reach —
    /// so the store those grants mint from is held here, once per service, and the refresh
    /// token of a hosted sign-in is minted by the emulator's own credential machinery exactly
    /// as an operation's is (`crate::state::mint_refresh_token`, which hands the caller the
    /// secret and leaves no credential behind in the store).
    credentials: ::emulator_server::CredentialStore,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        // Every modelled operation, each served AUDITED and inside that behind the layers
        // this service decides a request through — the table, the wrapping order and the
        // read/write kind of each call are stated once, in [`management_events`].
        let audited = management_events::audited_table(&engine);
        Self {
            entry: browser_answers::SharedWithEveryOrigin::new(
                error_wire::NamingTheErrorShape::new(RequestIdEnvelopeDefinition::header_only(
                    unsigned_request::MissingCredentialDefinition::new(
                        crate::ServiceDefinition::new(Arc::clone(&engine)),
                    ),
                )),
            ),
            engine,
            audited,
            protocol: error_wire::ErrorWireProtocol::new(),
            credentials: ::emulator_server::CredentialStore::default(),
        }
    }
}

/// One modelled operation, served BEHIND the WAFv2 web ACL associated with the user pool
/// the request addresses.
///
/// A web ACL is "a set of rules that defines the strategy that WAF uses to inspect and
/// handle web requests" and it sits in FRONT of the resource it is associated with, so it
/// is asked ahead of everything the operation itself decides about the request — the
/// parameters, the app client, the credential and the pool's own records, none of which a
/// request it blocks ever reaches. A pool with no web ACL associated, and an operation no
/// web ACL decides, are served exactly as they were before web ACLs were read at all; the
/// whole decision and the answer it renders are [`web_acl`]'s.
///
/// A `CustomRequestHandling`'s inserted headers are deliberately not carried onto the
/// request the operation goes on to serve: WAF inserts them "into the web request" for the
/// ORIGIN to read, and an operation of this service is addressed entirely by its modelled
/// input rather than by a header of its request, so there is nothing here that would read
/// one.
struct BehindWebAcl<Eng> {
    /// The operation shape name, which is both this entry's routing key and the name
    /// [`web_acl::governs`] asks about.
    name: &'static str,
    /// The shared engine, so the web ACL the wafv2 control plane stored for this pool is
    /// read from the one store every service of this emulator shares.
    engine: Arc<Eng>,
    /// The operation this one wraps, served for every request the web ACL let through.
    operation: Box<dyn ErasedOperation>,
}

impl<Eng> BehindWebAcl<Eng> {
    /// Put `operation`, already constructed from the shared engine, behind the web ACL.
    fn new(name: &'static str, engine: Arc<Eng>, operation: Box<dyn ErasedOperation>) -> Self {
        Self {
            name,
            engine,
            operation,
        }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for BehindWebAcl<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let (refused, logged) = web_acl::refusal(&*self.engine, self.name, req);
            // What the web ACL LOGS about the request it has just decided, delivered to
            // the destination its own `LoggingConfiguration` names: WAF records the
            // request it inspected, so the record is delivered for a request it refused
            // at the edge as much as for one it let through to the operation.
            if let Some(logged) = logged.as_ref() {
                ::service_com_amazonaws_wafv2_awswaf_20190729::service::logs::deliver(ctx, logged)
                    .await;
            }
            if let Some(refused) = refused {
                return refused;
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// One modelled operation, served so that a refusal of a modelled `@length` on a LIST
/// states the list the caller submitted.
///
/// An Amazon Cognito constraint refusal is built from the request — `1 validation error
/// detected: Value '<value>' at '<member path>' failed to satisfy constraint:
/// <requirement>` — so the value between the quotes is part of the rule rather than prose.
/// The framework's constraint walk stores a RENDERING of that value on each violation, and
/// for a COLLECTION it has only the count (`<n> items`), so a clause on a collection past
/// its `@length` reports `Value '3 items'` where Amazon Cognito reports the entries that
/// were submitted. The `override_refusal` seam cannot repair that — it is handed the
/// violations alone, never the request they came from — so the restoring step happens
/// here, per operation, where the input can be re-read.
///
/// Nothing else is re-implemented, and no check is repeated with different words: the
/// violations come from the framework's own machinery (the protocol's deserializer and
/// `constraints::validate` over the built input), the envelope the sentence is stated in
/// from the framework's own `constraints::envelope` ([`stated_report`]), and the status from
/// the framework's refusal channel. A request
/// this wrapper does not refuse is handed to the generated [`ErasedOperation::run`], which
/// owns deserialize -> validate -> handle -> serialize, telemetry and every modelled
/// error. The cost is DELIBERATE: a valid request's body is read twice, once here and once
/// in the operation's own sequence, because the framework hands no already-built input to
/// an operation.
struct WithSubmittedValues<O> {
    operation: O,
}

impl<O> WithSubmittedValues<O> {
    /// Wrap one operation, already constructed from the shared engine.
    fn new(operation: O) -> Self {
        Self { operation }
    }
}

/// `violation` with the clause's value half stating the value the caller submitted, and its
/// `@pattern` requirement quoted the way Amazon Cognito quotes one.
///
/// Three renderings of one clause, each delegated to the one place that owns it:
///
/// * the framework's constraint walk has no rendering for a COLLECTION, so a clause on a
///   list or a map over or under its `@length` carries the walk's `<n> items` / `<n> entries`
///   summary, which is not a value any caller sent: it is replaced by the collection as
///   `echo` renders it ([`quoting_the_submitted_collection`]);
/// * that walk ELIDES a long value into the clause at a ceiling of its own, while Amazon
///   Cognito quotes the whole value the request carried: the elided half is replaced by that
///   value ([`quoting_the_whole_submitted_value`], within [`MAX_QUOTED_VALUE`]);
/// * a `@pattern` requirement is quoted as the expression Amazon Cognito publishes for the
///   violated member's target shape, which for most of this model's shapes is the modelled
///   text WITHOUT the `^`/`$` a whole-value pattern is written with ([`unanchored`]) and for
///   the shapes it publishes anchored is that text as the model writes it
///   ([`pattern_as_stated`]). The CHECK is still the model's pattern as written: only this
///   rendering decides the pair.
///
/// The last of those is one half of [`requirement_as_stated`], which owns BOTH of this
/// endpoint's requirement renderings: the `@pattern` expression and the order an
/// enumerated type's value set is listed in.
///
/// Every other clause keeps the framework's own rendering, which already states the bytes the
/// caller submitted, and a value the echo bounds declined to render keeps the framework's
/// text rather than losing the clause.
///
/// A member whose value this endpoint WITHHOLDS takes none of the three: its clause names
/// the member and the requirement and quotes nothing at all
/// ([`withholds_the_submitted_value`]), so the submitted value reaches none of the
/// renderings above. The one thing kept from the echo for such a member is whether the
/// request submitted any TEXT there ([`noting_an_empty_submitted_value`]), which discloses
/// nothing.
///
/// The one marked member whose value Amazon Cognito quotes anyway
/// ([`VALUE_STATED_DESPITE_THE_MARK`]) is restored from the echo, the only place such a
/// value survives the walk that withheld it ([`withheld_value_quoted`]).
fn quoting_the_submitted_value(
    operation: &str,
    violation: Violation,
    echo: SubmittedEcho,
) -> Violation {
    if withholds_the_submitted_value(&violation) || states_a_blobs_byte_count(&violation) {
        // Withheld on the violation itself, which is what the renderer reads: the clause is
        // spelled from the violation's own `sensitive` flag, so a member the WALK did not
        // mark — one sitting inside a shape the model marks ([`MARKED_SHAPE_MEMBERS`]) —
        // is marked here, and the value the walk recorded is dropped with it.
        let withheld = Violation {
            sensitive: true,
            value: None,
            ..violation
        };
        return requirement_as_stated(
            operation,
            &noting_an_empty_submitted_value(withheld, &echo),
        );
    }
    let quoted = quoting_the_whole_submitted_value(
        quoting_the_submitted_collection(withheld_value_quoted(violation, &echo), echo.clone()),
        &echo,
    );
    requirement_as_stated(operation, &quoted)
}

/// Whether the value `violation` carries is the validating walk's own SUMMARY of a BLOB's
/// size rather than anything a caller sent ([`blob_byte_count`]).
///
/// A blob has no text rendering at all, so the walk states `<n> bytes` where a clause would
/// quote a value — and `<n> bytes` is not a value any caller submitted. Amazon Cognito states
/// such a clause with no value at all: the member and the requirement, which is the same half
/// a clause about a member whose value this endpoint withholds drops.
fn states_a_blobs_byte_count(violation: &Violation) -> bool {
    violation
        .value
        .as_deref()
        .and_then(blob_byte_count)
        .is_some()
}

/// `violation` with the REQUIREMENT half of its clause worded the way this endpoint words
/// it, and every other half of the clause left exactly as the framework built it.
///
/// Two requirement classes are stated by the SHAPE the violated member targets rather than
/// by the member, the operation or the depth the value sat at — so both are applied here, in
/// the one place every refusal of this service passes through, rather than per operation:
///
/// * a `@pattern` expression is published as the expression the violated member's TARGET
///   SHAPE advertises, which is the modelled text with the whole-value `^`/`$` pair dropped
///   for most of this model's shapes and the modelled text as written for the shapes this API
///   publishes anchored ([`pattern_as_stated`]);
/// * an enumerated type's admissible set is the set this API PUBLISHES for that type — the
///   values it declares, plus the ones the live service enumerates beside them
///   ([`published_constraints::ENUM_VALUE_SETS_PUBLISHED`]) — enumerated in the order the
///   set's own HASH
///   TABLE is walked — ascending bucket of each value's string hash, two values of one
///   bucket read from the head each was pushed onto — rather than in the order the model
///   declares them or a sort of them
///   ([`in_hashed_enum_order`]). `FeedbackValueType`, declared `Valid`, `Invalid`
///   (`smithy_query(query="shape",shape="FeedbackValueType")`), is stated `[Invalid,
///   Valid]`; `UpdateReplicaStatusType`'s two values fall in ascending buckets, so its set
///   reads in declaration order. The order is computed from the declared values
///   themselves, so a type the model gains needs no row anywhere.
///
/// The CHECK is untouched by either: the model's pattern as written is still what refused
/// the value, and the set that refused it still holds exactly the model's values — a value
/// only the published set lists is refused exactly as before, the publication deciding what
/// the message advertises and nothing else.
fn requirement_as_stated(operation: &str, violation: &Violation) -> Violation {
    match &violation.kind {
        ViolationKind::Pattern(pattern) => Violation {
            kind: ViolationKind::Pattern(pattern_as_stated(
                operation,
                &violation.path,
                pattern,
            )),
            ..violation.clone()
        },
        // The SET first — the values this API publishes for the type, where they are not the
        // ones it declares ([`published_constraints::ENUM_VALUE_SETS_PUBLISHED`]) — and the
        // ORDER over whatever set that left, so one type's published values are listed in the
        // same order its declared ones would be.
        ViolationKind::EnumValue(_) => in_hashed_enum_order(&in_stated_enum_order(
            violation,
            published_constraints::ENUM_VALUE_SETS_PUBLISHED,
        )),
        _ => violation.clone(),
    }
}

/// The clauses of one refusal of `operation` in the order this endpoint states them: the
/// members whose value the refusal STATES ahead of the members whose value it withholds and,
/// on each side of that split, in the order the validating walk found them; and within ONE
/// member the order that operation states THAT member's requirements in ([`clause_order`],
/// which owns both orders).
///
/// Amazon Cognito reports a value carrying too LITTLE for its member before it reports the
/// FORM of that value on most members of most of its operations: a member submitted EMPTY is
/// reported as under its floor and then as outside its expression — the floor being the one
/// requirement a value can fail by carrying nothing for the expression to be read as a measure
/// of — while the members recorded the other way round report the form first. Which members of
/// which operations those are is [`clause_order`]'s, the tree's one statement of it, and every
/// other requirement follows the
/// expression either way: a value both outside its `@pattern` and past its `@length` maximum
/// is reported for its form first and for its ceiling second. Only the owned vector the
/// renderers take is rebuilt here.
///
/// Nothing but the order changes: each clause, its member path, the value it quotes and its
/// requirement stay the ones [`requirement_as_stated`] and the framework's own walk wrote,
/// and the set of clauses is the same one, so a request is never refused for more or fewer
/// rules than it broke.
fn in_stated_clause_order(operation: &str, violations: &[Violation]) -> Vec<Violation> {
    clause_order::in_recorded_clause_order(operation, violations)
        .into_iter()
        .cloned()
        .collect()
}

/// The report this endpoint states over `violations`: the framework's own envelope
/// ([`envelope_over`]) over the clause each violation is stated as ([`stated_clause`]), or
/// the clause `grouped` states at the COLLECTION a violation's own element or value belongs
/// to ([`collection_constraints`]).
///
/// An identical clause is stated ONCE: a grouped clause names the member, the whole
/// collection and the whole set, so however many of a collection's entries the walk
/// reported, one offending collection is one validation error. Every clause the grouping
/// does not cover keeps its own place and its own text.
///
/// The one place both of this service's refusal paths render their message, so a request
/// refused before a handler ran and one refused by the walk behind this file's own wrapper
/// cannot be worded two ways — the grouping being empty for the former, which is handed the
/// violations alone and never the request the collection would be read from.
fn stated_report(
    violations: &[Violation],
    grouped: &::std::collections::HashMap<String, String>,
) -> Option<String> {
    // Dedupe through a set rather than by scanning what is already collected, so the cost
    // stays linear in the clause count.
    let mut stated: ::std::collections::HashSet<String> = ::std::collections::HashSet::new();
    let clauses: Vec<String> = violations
        .iter()
        .map(|violation| {
            grouped
                .get(&violation.path)
                .cloned()
                .unwrap_or_else(|| stated_clause(violation))
        })
        .filter(|clause| stated.insert(clause.clone()))
        .collect();
    envelope_over(&clauses)
}

/// The clause `violation` is stated as: the framework's own rendering, over the violation the
/// renderings above left.
///
/// Amazon Cognito's clause quotes the value a request carried at the refused member,
/// WHATEVER that value is — the recorded refusal of an `EmailSubject` submitted EMPTY states
/// `Value '' at 'verificationMessageTemplate.emailSubject' …`, quoting the nothing that was
/// sent — so no value half is dropped here. The one member class whose value this endpoint
/// states nothing of is the one the model MARKS, and that is decided upstream, where the
/// submitted value reaches no rendering at all
/// ([`withholds_the_submitted_value`]): such a violation stays withheld, and the framework
/// renders it as the member and the requirement alone.
///
/// An ABSENT member keeps the `Value null at …` the framework states an absence with.
fn stated_clause(violation: &Violation) -> String {
    violation.message()
}

/// The members of this model whose clause quotes the modelled `@pattern` CHARACTER FOR
/// CHARACTER, the `^`/`$` pair included, named as a clause names a member (lowerCamel).
///
/// Each row is a member whose TARGET SHAPE Amazon Cognito is recorded publishing as the model
/// writes it — the expression describes the WHOLE value, and a clause quoting it unanchored
/// would advertise that a value merely CONTAINING a conforming run is admissible, which is
/// not what the member admits:
///
/// * the two that address a set of terms documents — `TermsId`, targeting `TermsIdType`
///   (`^[0-9a-fA-F]{8}-…-[0-9a-fA-F]{12}$`), and `TermsName`, targeting `TermsNameType`
///   (`^(terms-of-use|privacy-policy)$`); `smithy_query(query="shape",shape="TermsIdType")`
///   and `…shape="TermsNameType"`;
/// * `ManagedLoginBrandingId`, targeting `ManagedLoginBrandingIdType` (the same anchored UUID
///   form, `smithy_query(query="shape",shape="ManagedLoginBrandingIdType")`);
/// * `SessionId`, the session a revocation names, targeting `SessionIdType`
///   (`^(tkn|sso)[a-z0-9]{25}$`, `smithy_query(query="shape",shape="SessionIdType")`);
/// * `CIMDPolicyId`, the client-metadata policy an operation addresses, targeting
///   `CIMDPolicyIdType` (`^[a-z0-9]+$`,
///   `smithy_query(query="shape",shape="CIMDPolicyIdType")`);
/// * `URLPatterns`, the list such a policy matches its client-metadata URLs with, whose
///   ELEMENT targets `URLPatternType` (`^https://[!$-;=@-\[\]_a-z~]+$`,
///   `smithy_query(query="shape",shape="URLPatternType")`) — a clause nested at a list member
///   takes this rendering through the same reading ([`collection_constraints`]).
///
/// The set is keyed by the MEMBER NAME because that is the only thing a violation carries
/// about which shape declared the expression — the framework's member schema names the
/// member, never its target — and these names are each the name of exactly one member
/// position of this model, whichever operation carries it (`TermsId` on `DeleteTerms`,
/// `DescribeTerms` and `UpdateTerms`; `TermsName` on `CreateTerms`, `DescribeTermsByClient`
/// and `UpdateTerms`; `ManagedLoginBrandingId` on `DeleteManagedLoginBranding`,
/// `DescribeManagedLoginBranding` and `UpdateManagedLoginBranding`; `SessionId` on
/// `AdminRevokeUserSession` and `RevokeUserSession`; `CIMDPolicyId` on `DescribeCIMDPolicy`,
/// `UpdateCIMDPolicy`, `DeleteCIMDPolicy`, `ListClientMetadataURLs` and
/// `UpdateClientMetadataURLState`; `URLPatterns` on `CreateCIMDPolicy` and
/// `UpdateCIMDPolicy`). So the rendering follows the shape, not the operation or the request:
/// every operation that addresses a terms document, a session or a client-metadata policy
/// states its expression the same way.
const PATTERN_QUOTED_AS_WRITTEN: &[&str] = &[
    "termsId",
    "termsName",
    "managedLoginBrandingId",
    "sessionId",
    "cIMDPolicyId",
    "uRLPatterns",
];

/// The expression Amazon Cognito publishes for a member carrying a user's PASSWORD, which is
/// not the one this model declares for the shape those members target.
///
/// `PasswordType` is `@pattern ^[\S]+$` in this model
/// (`smithy_query(query="shape",shape="PasswordType")`), and the recorded refusal of a
/// password outside the expression states `Member must satisfy regular expression pattern:
/// ^[\S]+.*[\S]+$` — the source Amazon Cognito's own validation layer holds for that member,
/// quoted with the `^`/`$` of a whole-value expression rather than without them.
const PASSWORD_PATTERN_PUBLISHED: &str = r"^[\S]+.*[\S]+$";

/// The members of this model whose clause quotes an expression OTHER than the text the model
/// declares, with the expression each publishes: every member that carries a user's password,
/// named as a clause names a member (lowerCamel).
///
/// A clause quotes the expression this API PUBLISHES for the violated member, and for a
/// password that is [`PASSWORD_PATTERN_PUBLISHED`] rather than the modelled text. The set is
/// keyed by the MEMBER NAME, as [`PATTERN_QUOTED_AS_WRITTEN`] is and for the same reason, over
/// the members of this model that target `PasswordType`: `Password` (`SignUp`,
/// `AdminSetUserPassword`, `ConfirmForgotPassword`), `TemporaryPassword` (`AdminCreateUser`)
/// and `PreviousPassword`/`ProposedPassword` (`ChangePassword`) — so the rendering follows the
/// shape rather than the operation, as every other rendering here does.
///
/// The CHECK is untouched: the model's own `@pattern` as written is what refused the value,
/// exactly as for the two renderings of the modelled text, so this decides only what the
/// message advertises.
const PATTERN_PUBLISHED_FOR: &[(&str, &str)] = &[
    ("password", PASSWORD_PATTERN_PUBLISHED),
    ("temporaryPassword", PASSWORD_PATTERN_PUBLISHED),
    ("previousPassword", PASSWORD_PATTERN_PUBLISHED),
    ("proposedPassword", PASSWORD_PATTERN_PUBLISHED),
];

/// The expression `AttributeNameType` declares in this model, which every member naming a
/// user attribute targets (`AttributeType.Name`, `MFAOptionType.AttributeName` and the
/// element of both attribute-name lists;
/// `smithy_query(query="shape",shape="AttributeNameType")`).
const ATTRIBUTE_NAME_PATTERN_MODELLED: &str = r"^[\p{L}\p{M}\p{S}\p{N}\p{P}\t\n\r ]+$";

/// The expression Amazon Cognito publishes for a member naming a user attribute, which is
/// the model's own account of what this endpoint holds such a name to: "in some older user
/// pools, the regex pattern for acceptable values of this parameter is
/// `[\p{L}\p{M}\p{S}\p{N}\p{P}]+`" (`AttributeType.Name` in this service's model) — the
/// declared text without the whitespace characters, and without the whole-value anchors a
/// clause drops.
const ATTRIBUTE_NAME_PATTERN_PUBLISHED: &str = r"[\p{L}\p{M}\p{S}\p{N}\p{P}]+";

/// The expression `SmsVerificationMessageType` declares in this model, which every member
/// carrying a pool's SMS MESSAGE template targets — the two the pool's configuration writes
/// (`SmsVerificationMessage`, `SmsAuthenticationMessage`), the one inside its verification
/// template (`VerificationMessageTemplateType$SmsMessage`) and the one inside its SMS MFA
/// configuration (`SmsMfaConfigType$SmsAuthenticationMessage`);
/// `smithy_query(query="shape",shape="SmsVerificationMessageType")`. The model writes it with
/// no whole-value anchors, so the common rendering leaves it exactly as written.
const SMS_MESSAGE_PATTERN_MODELLED: &str = r"\{####\}";

/// The expression Amazon Cognito publishes for such a template: the code PLACEHOLDER with the
/// run that spans newlines too written either side of it, which is the class its own validation
/// layer holds a message template to — the same text this endpoint already states for the
/// pool's invite-message template ([`invite_message_template`]), quoted as every `@pattern`
/// clause of this endpoint quotes an expression, without whole-value anchors.
///
/// The two describe the same values: a template is admitted exactly when the placeholder is
/// found in it, which is what the modelled text requires of it too, so this decides only what
/// the message advertises.
const SMS_MESSAGE_PATTERN_PUBLISHED: &str = r"(?s).*\{####\}(?s).*";

/// The SHAPES of this model whose clause quotes an expression other than the text they
/// declare, keyed by the DECLARED text — which is what a violation carries about the shape
/// that refused the value, and which names exactly one shape wherever a row stands here.
///
/// [`PATTERN_PUBLISHED_FOR`] is the same rendering keyed by the MEMBER, for a shape whose
/// declared text several shapes of this model share; a shape whose text is its own is keyed
/// here instead, so every member that targets it — at any depth, in any operation, as a
/// list's element as much as a structure's member — is rendered by the shape rather than by
/// a list of the positions it appears at.
const PATTERN_PUBLISHED_FOR_DECLARED: &[(&str, &str)] = &[
    (
        ATTRIBUTE_NAME_PATTERN_MODELLED,
        ATTRIBUTE_NAME_PATTERN_PUBLISHED,
    ),
    (SMS_MESSAGE_PATTERN_MODELLED, SMS_MESSAGE_PATTERN_PUBLISHED),
];

/// The expression this API PUBLISHES for the member at `path`, whose target shape declares
/// `pattern`, or `None` where it publishes the declared text itself under one of the two
/// renderings of it.
///
/// Two keys, because a violation carries exactly two facts about where the expression came
/// from: the member it was broken at and the text that broke it. A shape whose declared text
/// is shared with other shapes of this model is keyed by the MEMBER
/// ([`PATTERN_PUBLISHED_FOR`]); one whose text is its own is keyed by that TEXT
/// ([`PATTERN_PUBLISHED_FOR_DECLARED`]), which reaches every member targeting it.
fn published_expression(path: &str, pattern: &str) -> Option<&'static str> {
    let member = path.split('.').next_back().unwrap_or(path);
    PATTERN_PUBLISHED_FOR
        .iter()
        .find(|(published_for, _)| *published_for == member)
        .or_else(|| {
            PATTERN_PUBLISHED_FOR_DECLARED
                .iter()
                .find(|(declared, _)| *declared == pattern)
        })
        .map(|(_, published)| *published)
}

/// The `@pattern` expression a clause about the member at `path` quotes, over the modelled
/// `pattern` that refused the value, on the operation that was called.
///
/// A clause states the expression Amazon Cognito PUBLISHES for that member, which is this
/// model's declared text under one of two renderings, or — for the members this API publishes
/// another expression for entirely — that expression:
///
/// * for a member one OPERATION publishes a grammar of its own for
///   ([`published_constraints::expression`]) that grammar, where it is the one that refused
///   the value — which on most of those operations is the grammar that member admits and is
///   refused by, and on the rest the wider text their validation layer advertises for a value
///   outside it, the modelled pattern still deciding the request;
/// * for a member this API publishes an expression of its own for
///   ([`published_expression`]) that expression, which the model does not declare — a user's
///   password, and the name of a user attribute;
/// * for the members whose target shape this API publishes anchored
///   ([`PATTERN_QUOTED_AS_WRITTEN`]) the modelled text itself,
///   anchors and all;
/// * for every other patterned member the modelled text without the whole-value `^`/`$` pair
///   ([`unanchored`]), which is the expression a value has to satisfy once the pair that
///   turns a find into a whole-string match is taken off.
///
/// The published expression is also the one such a member's request is DECIDED by
/// ([`satisfies_the_published_expression`] for the publications keyed by the member and by
/// the declared text, [`published_constraints`] for those keyed by the operation too), so the
/// expression a clause advertises cannot
/// differ from the one that refused the value; for every other member the CHECK is the
/// model's pattern as written, so the two renderings of the declared text differ only in
/// what the message advertises.
///
/// The LAST segment of the path names the member, so a member at any depth is rendered by
/// the shape it targets rather than by the position it sat at; a map ENTRY's path ends in the
/// collection step rather than in a member name, so a key's clause keeps the common
/// rendering.
fn pattern_as_stated(operation: &str, path: &str, pattern: &str) -> String {
    if let Some(published) = published_constraints::expression(operation, path) {
        return published.to_string();
    }
    let member = path.split('.').next_back().unwrap_or(path);
    if let Some(published) = published_expression(path, pattern) {
        return published.to_string();
    }
    if PATTERN_QUOTED_AS_WRITTEN.contains(&member) {
        return pattern.to_string();
    }
    unanchored(pattern)
}

/// `violation` with the value half of an ABSENT member's clause dropped where the model marks
/// that member's value as one this endpoint does not disclose.
///
/// A clause of this endpoint about a marked member names the member and the requirement alone
/// — `Value at '<member path>' failed to satisfy constraint: <requirement>`
/// ([`withholds_the_submitted_value`]) — and that holds for a member the request left OUT as
/// well: Amazon Cognito is recorded refusing a request carrying no access token at all with
/// `Value at 'accessToken' … Member must not be null`, with no `null` in the value half
/// either. The absence is found while READING the request, before any member's schema is
/// walked, so nothing upstream reads the mark for such a member
/// (`services/common/src/validation.rs` records it unmarked); it is read HERE, off the
/// operation's own input schema, so no member, operation or shape is named and a member the
/// model marks later is withheld with no row to add.
///
/// The one marked member whose value Amazon Cognito quotes anyway
/// ([`VALUE_STATED_DESPITE_THE_MARK`]) keeps the `Value null at …` an absence is otherwise
/// stated with, and so does every member the model does not mark.
fn withholding_an_absent_marked_member(
    schema: &::aws_smithy_schema::Schema,
    violation: Violation,
) -> Violation {
    if violation.sensitive
        || !matches!(violation.kind, ViolationKind::MissingRequiredMember)
        || states_the_value_despite_the_mark(&violation.path)
        || !marks_the_value_at(schema, &violation.path)
    {
        return violation;
    }
    Violation {
        sensitive: true,
        value: None,
        ..violation
    }
}

/// Whether the model marks the value the member at `path` carries `@sensitive`, read off
/// `schema` — the operation's own input schema — rather than from any list of member names.
///
/// `@sensitive` on a shape covers everything inside it, so a path is marked as soon as one of
/// the members it passes through is: the walk stops at the first marked step. A path this
/// resolution cannot follow to the end is reported UNMARKED, which is the fail-safe
/// direction for a clause whose value half the framework already dropped.
fn marks_the_value_at(schema: &::aws_smithy_schema::Schema, path: &str) -> bool {
    let mut current = schema;
    for segment in path.split('.') {
        let Some(next) = member_at(current, segment) else {
            return false;
        };
        if marks_its_value(next) {
            return true;
        }
        current = next;
    }
    false
}

/// The schema of the member `segment` names inside `schema`: the structure member whose name
/// a clause spells that way, else the element or value member a collection carries — which is
/// what the index and the `member`/`value` segments of a nested path step through.
fn member_at<'s>(
    schema: &'s ::aws_smithy_schema::Schema,
    segment: &str,
) -> Option<&'s ::aws_smithy_schema::Schema> {
    schema
        .members()
        .iter()
        .copied()
        .find(|member| {
            member.member_name().is_some_and(|name| {
                ::aws_smithy_schema_server::constraints::path::member(name) == segment
            })
        })
        .or_else(|| schema.member())
}

/// Whether `schema` carries the `@sensitive` trait, which the generated member schemas carry
/// for a member whose own declaration or whose target shape the model marks.
fn marks_its_value(schema: &::aws_smithy_schema::Schema) -> bool {
    schema.traits().is_some_and(|traits| {
        traits
            .get(&::aws_smithy_schema::traits::SensitiveTrait::TRAIT_ID)
            .is_some()
    })
}

/// Whether the clause `violation` is stated as quotes NO value, the member's being one this
/// endpoint does not disclose.
///
/// A constraint clause of this endpoint quotes the value the refused member carried, EXCEPT
/// where the model marks that member's value `@sensitive`: there the clause names the member
/// and the requirement alone — `Value at '<member path>' failed to satisfy constraint:
/// <requirement>` — which is the form Amazon Cognito is recorded refusing a username, a
/// secret hash, an access token and an auth-event feedback token with. The validating walk
/// decides which member that is, from the model's own trait, and says so on the violation it
/// records (`vendor/smithy-schema-server/src/constraints.rs`), so no member, operation or
/// shape is named here and a member the model marks later is withheld with no row to add.
///
/// [`VALUE_STATED_DESPITE_THE_MARK`] is the one exception, and the recorded refusals behind
/// it are why it exists.
fn withholds_the_submitted_value(violation: &Violation) -> bool {
    (violation.sensitive || sits_below_a_marked_shape(&violation.path))
        && !states_the_value_despite_the_mark(&violation.path)
}

/// The members of this model that carry a MARKED SHAPE, whose every value a clause of this
/// endpoint therefore states nothing of: `UserContextData`, "contextual data, such as the
/// user's device fingerprint, IP address, or location"
/// (`smithy_query(query="shape",shape="UserContextDataType")`, which carries the mark on the
/// STRUCTURE and targets each of its own members at an unmarked `StringType`).
///
/// The validating walk reads the mark off the member it found the value AT, so a value
/// sitting inside a marked shape reaches the renderers with nothing withheld — while
/// `@sensitive` on a shape covers everything inside it, which is what marking a structure
/// means. The set is keyed by the MEMBER the marked shape arrives in, as every other set of
/// this file is and for the same reason, so a clause about any member below it states no
/// value either.
const MARKED_SHAPE_MEMBERS: &[&str] = &["userContextData"];

/// Whether the member at `path` sits inside one of [`MARKED_SHAPE_MEMBERS`].
///
/// Read over every step of the path, so a marked shape nested at any depth withholds the
/// values below it; the path of the marked member itself is one of those steps, which keeps
/// a clause about the shape as a whole withheld too.
fn sits_below_a_marked_shape(path: &str) -> bool {
    path.split('.')
        .any(|step| MARKED_SHAPE_MEMBERS.contains(&step))
}

/// The marked members of this model whose value a clause of this endpoint quotes anyway,
/// named as a clause names a member (lowerCamel): the app client id.
///
/// An app client's ID identifies the client a call ran against and authenticates nothing —
/// the unauthenticated half of this API requires it of callers holding no credential at all,
/// so it travels in every browser that signs a user in — and Amazon Cognito's recorded
/// refusals state it: a `ClientId` outside its `@pattern` is refused `Value '<the client
/// id>' at 'clientId' failed to satisfy constraint: …`. The client's own SECRET, the
/// credential beside that id, is not here and stays withheld. The same split is the one
/// [`management_events::RECORDED_IDENTIFIER_MEMBERS`] draws over what a RECORD of a call
/// carries, stated again here because the two are different reports and a member may join
/// one without joining the other.
///
/// The set is keyed by the MEMBER NAME because that is all a violation carries about which
/// shape declared the value — the framework's member schema names the member, never its
/// target — and `ClientId` is the name of exactly one member position of this model,
/// whichever operation carries it.
const VALUE_STATED_DESPITE_THE_MARK: &[&str] = &["clientId"];

/// Whether the member at `path` is one of [`VALUE_STATED_DESPITE_THE_MARK`].
///
/// The LAST segment names the member, so a member at any depth is decided by the shape it
/// targets rather than by the position it sat at, exactly as [`pattern_as_stated`] reads a
/// path.
fn states_the_value_despite_the_mark(path: &str) -> bool {
    let member = path.split('.').next_back().unwrap_or(path);
    VALUE_STATED_DESPITE_THE_MARK.contains(&member)
}

/// `violation`, carrying the one fact about a WITHHELD value this endpoint's report still
/// reads: that the request submitted no text at all at that member.
///
/// The withholding is left exactly as the walk recorded it, so the clause still states no
/// value at all; the empty string is stored for such a member and nothing else ever is, and
/// it is no value a caller can be disclosed by.
///
/// A violation whose echo the bounds declined to render, and one whose member carried text,
/// are handed back untouched.
fn noting_an_empty_submitted_value(violation: Violation, echo: &SubmittedEcho) -> Violation {
    let SubmittedEcho::Rendered(submitted) = echo else {
        return violation;
    };
    if !submitted.is_empty() {
        return violation;
    }
    Violation {
        value: Some(String::new()),
        ..violation
    }
}

/// `violation` with the clause's value half restored where the framework WITHHELD it.
///
/// The framework's constraint walk drops the value of a `@sensitive` member from the
/// violation and says so on it, so its clause names the member alone. For the one marked
/// member whose value Amazon Cognito quotes anyway — [`VALUE_STATED_DESPITE_THE_MARK`],
/// which is all this is reached for — the value is restored from the echo, the one bounded
/// rendering of the submitted value, and the withholding is cleared with it so the renderer
/// states what was restored.
///
/// A violation the walk did not withhold, and one whose echo the bounds declined to render,
/// are handed back untouched.
fn withheld_value_quoted(violation: Violation, echo: &SubmittedEcho) -> Violation {
    let SubmittedEcho::Rendered(submitted) = echo else {
        return violation;
    };
    if !violation.sensitive {
        return violation;
    }
    Violation {
        value: Some(submitted.clone()),
        sensitive: false,
        ..violation
    }
}

/// The prose Amazon Cognito answers a `Domain` that is not a name a user pool's hosted
/// domain may take, in place of the constraint report the framework would render \u2014 or `None`
/// where this refusal is not that one.
///
/// Amazon Cognito validates the domain name a request ASKS FOR itself and reports a character
/// a domain name
/// cannot carry in its own sentence, naming the characters a domain may carry and the format
/// a name has to follow, rather than as a clause about a member. The format it quotes is the
/// expression the model declares for a domain name, taken from the violation rather than
/// restated here, so the sentence cannot drift from the pattern that refused the name \u2014 and
/// quoted as the MODEL writes it, anchors included, because the prose states the expression a
/// WHOLE name must match rather than the one a clause quotes.
///
/// Only an `operation` that asks for a name answered it before; now the operations that
/// address a domain BY ITS NAME never reach it, because the pattern is not what decides their
/// request ([`DOMAIN_ADDRESSING_OPERATIONS`], [`served_despite`]) — the create judges the
/// name against the form of the kind of domain asked for, answering this same sentence
/// ([`crate::state::domain_name_form_message`]), and the operations that address a domain the
/// pool already has resolve the name with their own lookup. It stands for any other operation
/// the model binds the member on, and only for a request refused for the FORM of its domain
/// name and nothing else: a
/// request that breaks another member's constraint too is a refusal of more than this
/// sentence reports, so the framework's envelope stands.
fn domain_name_prose(violations: &[(Violation, SubmittedEcho)]) -> Option<String> {
    if violations
        .iter()
        .any(|(violation, _)| violation.path != DOMAIN_MEMBER_PATH)
    {
        return None;
    }
    violations
        .iter()
        .find_map(|(violation, _)| match &violation.kind {
            ViolationKind::Pattern(pattern) => {
                Some(crate::state::domain_name_form_message(pattern))
            }
            _ => None,
        })
}

/// The sentence Amazon Cognito answers a request that names no user pool to work on, in
/// place of the constraint report the framework would render — or `None` where this refusal
/// is not that one.
///
/// Amazon Cognito resolves the pool a request addresses before it reads anything else about
/// that request, so a request carrying no pool id at all is refused by the null check that
/// resolution opens with: the member as the MODEL names it ([`USER_POOL_ID_MEMBER`]), then
/// that it must not be null, and nothing about a value or a constraint. A pool id that WAS
/// supplied keeps the constraint report, whatever its shape — that report quotes the value
/// the request carried, which is what it is for — and so does every other member, present or
/// absent.
///
/// The sentence is the WHOLE refusal, because the check it comes from is the first thing the
/// request meets: a request that also breaks another member's rule is still refused for the
/// pool it never named, and the other member is not reported beside it.
fn absent_user_pool_id_sentence<'v>(
    violations: impl IntoIterator<Item = &'v Violation>,
) -> Option<String> {
    violations
        .into_iter()
        .any(|violation| {
            violation.path == USER_POOL_ID_MEMBER_PATH
                && matches!(violation.kind, ViolationKind::MissingRequiredMember)
        })
        .then(|| format!("{USER_POOL_ID_MEMBER} must not be null"))
}

/// The sentence Amazon Cognito answers a request that asks an app client for more allowed
/// OAuth scopes than a user pool admits, in place of the constraint report the framework
/// would render — or `None` where this refusal is not that one.
///
/// The number of scopes an app client may be given is a QUOTA of the user pool, and Amazon
/// Cognito reports a request past it as a quota: the sentence names the limit and nothing
/// the request carried, where the constraint walk can only state the member position and
/// quote the whole submitted list back — a message that grows with the request instead of
/// naming the bound it broke. The limit is taken from the VIOLATION, which carries the
/// maximum the model declares for the member
/// (`smithy_query(query="operation",operation="CreateUserPoolClient,UpdateUserPoolClient")`
/// puts `AllowedOAuthScopes` in `ScopeListType`, `@length` 0..50 on both), so the sentence
/// cannot drift from the bound that refused the request and no limit is restated here.
///
/// Keyed by the MEMBER rather than by the operation: the two app-client writes are the
/// operations this model binds that member on, and each is held to the same quota.
///
/// The code it travels under follows the OPERATION rather than the sentence
/// ([`scope_quota_code`]): the create that asks for a new app client past the quota is
/// refused as a quota, and the update of a client the pool already holds as a bad parameter.
///
/// The sentence is the WHOLE refusal, and only for a request refused for that quota and
/// nothing else: a request that breaks another member's rule too is a refusal of more than
/// this sentence reports, so the framework's envelope stands for it — the same boundary
/// [`domain_name_prose`] draws.
fn scope_quota_sentence(violations: &[Violation]) -> Option<String> {
    let quota = violations
        .iter()
        .try_fold(None, |stated, violation| match &violation.kind {
            ViolationKind::MaxLength(limit)
                if violation.path == ALLOWED_OAUTH_SCOPES_MEMBER_PATH =>
            {
                Ok(stated.or(Some(*limit)))
            }
            // A violation of another class, or about another member, is a refusal this
            // sentence does not report.
            _ => Err(()),
        });
    let Ok(Some(limit)) = quota else {
        return None;
    };
    Some(format!(
        "The limit for user pool total allowed oauth scopes is: {limit}."
    ))
}

/// The sentence Amazon Cognito answers a request submitting a user attribute VALUE longer
/// than an attribute value may be, in place of the constraint report the framework would
/// render — or `None` where this refusal is not that one.
///
/// The ceiling on an attribute value is a check against the pool's SCHEMA rather than a
/// clause about a member position, so Amazon Cognito states it per ATTRIBUTE: the attribute
/// the request named beside the rejected value and the maximum that value may have
/// ([`crate::state::attribute_value_too_long_message`], the one statement of that sentence,
/// which the attribute UPDATES already answer from their own handler). The maximum is taken
/// from the VIOLATION, which carries the one the model declares
/// (`smithy_query(query="shape",shape="AttributeType")`: `Value` targets
/// `AttributeValueType`), so the sentence cannot drift from the bound that refused the
/// request; the rejected value is quoted nowhere, a value past a maximum being longer than
/// the maximum.
///
/// The attribute's NAME is a SIBLING of the refused value, which no violation carries, so it
/// is read off the request the violations were found in
/// ([`submitted_request_leaves`]) at the position beside the one the clause
/// names. A request whose name the reading's bounds declined to collect keeps the
/// framework's own clause, which is the fail-safe direction.
///
/// Keyed by the MEMBER rather than by the operation, as every rendering of this file is: the
/// operations this model binds `UserAttributes` on are the two registrations and the two
/// attribute updates, and a value past the ceiling is held to the same sentence on each —
/// the updates reaching it in their handler, which has the pool's schema beside the
/// submitted pairs ([`served_despite`]), and the registrations here.
///
/// The sentence is the WHOLE refusal, and only for a request refused for that ceiling and
/// nothing else: the schema is judged once the request's own shape is read, so a request
/// that breaks another member's rule keeps the framework's envelope — the same boundary
/// [`domain_name_prose`] draws.
///
/// Only the READ of the request is compiled per operation (its input type is what the
/// deserializer builds); which position the violations name and what the sentence says are
/// decided by [`attribute_value_ceiling_position`] and
/// [`attribute_value_ceiling_message`], which are compiled once for the whole endpoint.
fn attribute_value_ceiling_sentence<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    violations: &[Violation],
) -> Option<String> {
    let (name_path, maximum) = attribute_value_ceiling_asked(violations)?;
    // The one thing read at the operation's own input TYPE, so it is read here and the
    // sentence below names no operation type.
    let submitted = submitted_request_leaves::<O>(protocol, req);
    attribute_value_ceiling_of(&submitted, &name_path, maximum)
}

/// The member the ceiling sentence would be stated for, with the maximum that refused it — or
/// `None` where the refusal is not that ceiling alone.
///
/// Non-generic for the reason [`refusing_and_served`] is: a violation carries the member and
/// the bound, neither of which is about the input type the request was carried in.
fn attribute_value_ceiling_asked(violations: &[Violation]) -> Option<(String, i64)> {
    let ceiling = violations.iter().try_fold(None, |stated, violation| {
        match (&violation.kind, states_a_submitted_attribute_value(
            &violation.path,
            USER_ATTRIBUTES_MEMBER_PATH,
        )) {
            (ViolationKind::MaxLength(maximum), true) => {
                Ok(stated.or(Some((violation.path.as_str(), *maximum))))
            }
            // A violation of another class, or about another member, is a refusal this
            // sentence does not report.
            _ => Err(()),
        }
    });
    let Ok(Some((value_path, maximum))) = ceiling else {
        return None;
    };
    let name_path = format!(
        "{}{ATTRIBUTE_NAME_MEMBER_PATH}",
        value_path.strip_suffix(ATTRIBUTE_VALUE_MEMBER_PATH)?
    );
    Some((name_path, maximum))
}

/// The ceiling sentence itself, read off the leaves the request carried at the position
/// beside the one the clause names — one copy for every operation, as above.
fn attribute_value_ceiling_of(
    submitted: &[(String, String)],
    name_path: &str,
    maximum: i64,
) -> Option<String> {
    let (_, name) = submitted.iter().find(|(path, _)| path == name_path)?;
    Some(crate::state::attribute_value_too_long_message(
        name,
        usize::try_from(maximum).ok()?,
    ))
}

/// Whether the value the request submitted at the member `violation` reports satisfies the
/// expression this API PUBLISHES for that member ([`published_expression`]), which is the
/// expression a request about such a member is DECIDED by.
///
/// A member this API publishes an expression of its own for is held to THAT expression and
/// not to the one this model declares for its target shape: where the published text admits
/// a value the modelled text refuses, that value is one Amazon Cognito serves — a password
/// carrying whitespace INSIDE it is stored, signs in and counts that character toward the
/// policy's symbol requirement, where one carrying whitespace at either end is refused. A
/// published text NARROWER than the modelled one admits nothing the model refused, so such
/// a member is never served here. The published text is also the text the clause quotes
/// ([`pattern_as_stated`]), so the expression a refusal advertises and the expression that
/// decided the request cannot drift apart.
///
/// The value is read off the ECHO rather than off the violation, because the walk withholds
/// the value of a marked member and a password is one. A violation of another class, about a
/// member this API publishes no expression of its own for, or whose echo the bounds declined
/// to render, is not one this serves.
fn satisfies_the_published_expression(violation: &Violation, echo: &SubmittedEcho) -> bool {
    let ViolationKind::Pattern(modelled) = &violation.kind else {
        return false;
    };
    let Some(published) = published_expression(&violation.path, modelled) else {
        return false;
    };
    let SubmittedEcho::Rendered(submitted) = echo else {
        return false;
    };
    // The published text is the expression a CLAUSE quotes, which drops the whole-value
    // `^`/`$` pair; the CHECK is about the whole value, so the pair is put back before the
    // value is matched — otherwise a published expression would be satisfied by any value
    // merely CONTAINING a run that matches it.
    let whole_value = format!("^(?:{})$", unanchored(published));
    ::regex::Regex::new(&whole_value).is_ok_and(|expression| expression.is_match(submitted))
}

/// The members of this model that carry a LIST of user-attribute NAMES, named as a clause
/// names a member (lowerCamel): the names an attribute deletion removes
/// (`AdminDeleteUserAttributes.UserAttributeNames`, `DeleteUserAttributes.UserAttributeNames`)
/// and the names a user search asks for (`ListUsers.AttributesToGet`,
/// `ListUsersInGroup.AttributesToGet`). Each element targets `AttributeNameType`
/// (`smithy_query(query="shape",shape="AttributeNameListType,SearchedAttributeNamesListType")`).
const ATTRIBUTE_NAME_LIST_MEMBERS: &[&str] = &["userAttributeNames", "attributesToGet"];

/// The members of this model that carry a LIST of attribute name/value PAIRS, named the same
/// way: the attributes a registration or an update submits and the pass-through pairs a
/// pre-sign-up trigger is handed. Both are `AttributeListType`s over `AttributeType`, whose
/// `Name` targets `AttributeNameType` (`smithy_query(query="shape",shape="AttributeType")`).
const ATTRIBUTE_LIST_MEMBERS: &[&str] = &[USER_ATTRIBUTES_MEMBER_PATH, VALIDATION_DATA_MEMBER_PATH];

/// Whether the value at `path` NAMES a user attribute, and is therefore held to the
/// expression this API publishes for an attribute name ([`ATTRIBUTE_NAME_PATTERN_PUBLISHED`])
/// rather than to the wider text this model declares for `AttributeNameType`.
///
/// Read off the path's two ends — the member the value arrived under and the position it sat
/// at — so the element's own 1-based index and the collection step between them belong to the
/// framework's spelling rather than to this rule, and a member of that name at any depth is
/// decided by the shape it targets.
fn names_a_user_attribute(path: &str) -> bool {
    let mut segments = path.split('.');
    let Some(member) = segments.next() else {
        return false;
    };
    match segments.next_back() {
        Some(COLLECTION_STEP) => ATTRIBUTE_NAME_LIST_MEMBERS.contains(&member),
        Some(ATTRIBUTE_NAME_MEMBER_PATH) => ATTRIBUTE_LIST_MEMBERS.contains(&member),
        _ => false,
    }
}

/// The step the framework's own path spelling puts after a list element's position
/// (`<collection>.<position>.member`), restated here because a path is all this reading has
/// to go on.
const COLLECTION_STEP: &str = "member";

/// The violations a request earns for a value outside the expression this API PUBLISHES for
/// the member it was sent for, where this model's own `@pattern` for that member's target
/// shape ADMITTED it.
///
/// The other half of [`satisfies_the_published_expression`], and the same rule: a member this
/// API publishes an expression of its own for is decided by THAT expression and not by the
/// modelled one. Where the published text is wider, the modelled check refuses a value the
/// API serves, and that violation is dropped; where it is NARROWER — an attribute name, whose
/// published text carries none of the whitespace the modelled text admits — the modelled check
/// reports nothing about a value the API refuses, and the violation is added here.
///
/// The clause such a violation earns is the one every other clause of this endpoint gets: the
/// member path the walk would have reported it at, the value the request carried and the
/// published expression ([`pattern_as_stated`]) — and, for a value inside a COLLECTION, the
/// clause its collection earns with the whole declared set
/// ([`collection_constraints`]). A value that breaks the MODELLED expression too earns the
/// same clause twice, and one refusal states a clause once ([`stated_report`]), so no request
/// is reported for more rules than it broke.
///
/// Bounded by [`MAX_VIOLATIONS`], the ceiling the framework's own walk collects under, over
/// the leaves that walk's own deserializer read ([`submitted_request_leaves`]).
fn refused_by_the_published_expression<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    refused_attribute_names(submitted_request_leaves::<O>(protocol, req))
}

/// [`refused_by_the_published_expression`] over the leaves the request carried, which the
/// per-operation shim above reads: nothing here is about the input TYPE those leaves were
/// carried in, so one copy of this body serves every operation of this service instead of one
/// copy per operation.
fn refused_attribute_names(submitted: Vec<(String, String)>) -> Vec<Violation> {
    let Ok(expression) = ::regex::Regex::new(ATTRIBUTE_NAME_WHOLE_VALUE) else {
        return Vec::new();
    };
    submitted
        .into_iter()
        .filter(|(path, value)| names_a_user_attribute(path) && !expression.is_match(value))
        .take(MAX_VIOLATIONS)
        .map(|(path, value)| Violation {
            path,
            kind: ViolationKind::Pattern(ATTRIBUTE_NAME_PATTERN_PUBLISHED.to_string()),
            value: Some(value),
            sensitive: false,
        })
        .collect()
}

/// The expression this API PUBLISHES for an attribute name, as the CHECK applies it: the
/// whole-value form of [`ATTRIBUTE_NAME_PATTERN_PUBLISHED`].
const ATTRIBUTE_NAME_WHOLE_VALUE: &str = r"^(?:[\p{L}\p{M}\p{S}\p{N}\p{P}]+)$";

/// The longest a pagination token of a listing whose token targets `PaginationKey` may be,
/// which is not the maximum this model declares for that shape.
///
/// `PaginationKey` is `@length` 1..131072 in this model
/// (`smithy_query(query="shape",shape="PaginationKey")`), and such a listing is recorded
/// refusing a token longer than this as past its maximum — the ceiling Amazon Cognito's own
/// validation layer holds that member to. The CHECK and the clause both state this bound,
/// so the maximum a refusal advertises is the one that refused the token.
const PAGINATION_KEY_MAXIMUM_PUBLISHED: i64 = 65_535;

/// The operations whose pagination token targets `PaginationKey`, and are therefore held to
/// [`PAGINATION_KEY_MAXIMUM_PUBLISHED`]: the listings this model binds a `NextToken` of that
/// shape on
/// (`smithy_query(query="operation",operation="AdminListGroupsForUser,ListGroups,\
/// ListUsersInGroup,ListUserPoolClients,ListWebAuthnCredentials,AdminListUserSessions,\
/// ListUserSessions,ListUserPoolClientSecrets,AdminListUserAuthEvents")`). A listing whose
/// token targets another shape — `ListTerms` carries a `StringType`, the device and pool
/// listings a `SearchPaginationTokenType` or a `PaginationKeyType` — keeps the bound that
/// shape declares.
const PAGINATION_KEY_LISTINGS: &[&str] = &[
    "AdminListGroupsForUser",
    "ListGroups",
    "ListUsersInGroup",
    "ListUserPoolClients",
    "ListWebAuthnCredentials",
    "AdminListUserSessions",
    "ListUserSessions",
    "ListUserPoolClientSecrets",
    "AdminListUserAuthEvents",
];

/// The validation path of the `NextToken` member those listings carry their pagination token
/// in, as the framework spells a member path.
const NEXT_TOKEN_MEMBER_PATH: &str = "nextToken";

/// The violations a request earns for a pagination token longer than the maximum this API
/// PUBLISHES for it, where this model declares a wider one.
///
/// The same rule as [`refused_by_the_published_expression`], over a `@length` rather than a
/// `@pattern`: a member this API publishes a bound of its own for is decided by THAT bound.
/// The clause is the one the walk would have written had the model declared it — the member,
/// the token the request carried and the published maximum — so a caller reads the ceiling
/// that refused the value.
///
/// A token the MODEL's own maximum already refused earns the model's clause as well, and one
/// refusal states a clause once ([`stated_report`]), so the two cannot both be reported.
///
/// The operation arrives as its NAME rather than as a type parameter, so one copy of this
/// body serves every operation of this service instead of one copy per operation.
fn refused_by_the_published_maximum(operation: &str, req: &RtRequest) -> Vec<Violation> {
    if !PAGINATION_KEY_LISTINGS.contains(&operation) {
        return Vec::new();
    }
    let Some(submitted) = submitted_pagination_token(req) else {
        return Vec::new();
    };
    if i64::try_from(submitted.chars().count()).unwrap_or(i64::MAX)
        <= PAGINATION_KEY_MAXIMUM_PUBLISHED
    {
        return Vec::new();
    }
    vec![Violation {
        path: NEXT_TOKEN_MEMBER_PATH.to_string(),
        kind: ViolationKind::MaxLength(PAGINATION_KEY_MAXIMUM_PUBLISHED),
        // The whole value is what the CHECK above needed; the CLAUSE quotes it under the
        // ceiling this service holds every clause to ([`MAX_QUOTED_VALUE`]), so a token past
        // that ceiling is quoted elided exactly as any other long value is and no refusal is
        // sized by the request.
        value: Some(quoted_echo_up_to(&submitted, MAX_QUOTED_VALUE).into_owned()),
        sensitive: false,
    }]
}

/// The pagination token the REQUEST carried, read off its body — or `None` when the body
/// carries none, or none this reading can read.
///
/// Read from the body rather than from the leaves the shared walk collects
/// ([`submitted_request_leaves`]), because that walk declines to carry a value past the
/// ceiling it collects under and the token this is asked about is longer than any ceiling a
/// CLAUSE would quote: the published maximum is what decides it, so the whole value has to
/// be seen — and what a clause goes on to QUOTE of it is held to this service's own ceiling
/// by the caller. The body is the one the framework has already buffered and deserialized,
/// read over its top-level member of that name and nothing else.
fn submitted_pagination_token(req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    let read: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
    read.get(NEXT_TOKEN_MEMBER_MODELLED)?
        .as_str()
        .map(ToString::to_string)
}

/// That same member as the MODEL names it, which is how the request's own body writes it.
const NEXT_TOKEN_MEMBER_MODELLED: &str = "NextToken";

/// Whether `violation` is one this service does NOT refuse on, because Amazon Cognito
/// SERVES the request that carries it — the handler then answers it from stored state.
///
/// Three kinds of member reach this:
///
/// * A lookup addressed BY a hosted domain name reports the domain that name holds, and a
///   name no create could ever take holds none — so Amazon Cognito answers such a lookup with
///   the domain it found (none) rather than refusing the name's form, even though the model
///   declares that form on the member. The operations that ask a pool FOR a name do refuse it
///   ([`DOMAIN_NAMING_OPERATIONS`], [`domain_name_prose`]), which is where the name has to be
///   one the pool can take.
/// * A member carrying a CREDENTIAL the request presents to be verified is checked against
///   the stored secret rather than against its declared form: the machine-to-machine grant
///   "provides its client ID and secret"
///   (`smithy_query(query="operation",operation="GetClientToken")`) and either authenticates
///   that pair or does not, so a presented secret of any shape is answered by the grant's
///   own refusal, which says neither which half was wrong nor what was sent. Refusing its
///   FORM instead would both name the wrong class and quote the submitted secret back —
///   this service's constraint clause states the value a request carried — so a credential
///   no caller may read off a refusal would travel in one.
///
/// Only the form of the presented value is served this way: a required member the request
/// omitted carries no value to verify, so it keeps the framework's refusal.
///
/// A third kind is a PAGE SIZE under the minimum the model declares for it: the app-client
/// listing is recorded answering such a request with a page — HTTP 200 carrying its
/// `UserPoolClients` member — rather than refusing it, so the listing serves it and reports
/// the items a page of that size holds. Only the floor is served: a page size over the
/// declared maximum asks for more than the listing serves at once, which is not a page it
/// has, and keeps the framework's refusal.
///
/// A fourth is the VALUE of one submitted user attribute, past the maximum an attribute
/// value may have, on an operation that updates a stored user's attributes
/// ([`ATTRIBUTE_UPDATE_OPERATIONS`]): Amazon Cognito refuses that request too, but states
/// the ceiling per ATTRIBUTE — the attribute the request named and the maximum its value
/// may have — where the constraint walk can only state the member position and quote the
/// rejected value back. The attribute's NAME is a sibling of the refused value, which no
/// violation carries, so the request is served through to the handler and refused there
/// (`crate::state::plan_attribute_update`), which has the submitted pairs and the pool's
/// schema. Only that one member of those operations: every other value past a declared
/// maximum keeps the constraint report.
/// A fifth is the `ResourceArn` one of the tagging operations addresses a pool by
/// ([`TAGGING_OPERATIONS`]): Amazon Cognito reads that value as a user-pool ARN itself
/// rather than holding it to the FORM `ArnType` declares, and reports one it cannot read as
/// the invalid user-pool ARN it is ([`crate::state::invalid_user_pool_arn_message`]) — a
/// sentence that names the resource the service was asked about, where the constraint walk
/// can only state the member position and the expression the value missed. So a value
/// outside the member's expression, and one outside either of its declared length bounds,
/// are served through to the handler, which reads the ARN and quotes the value it could not
/// read in that sentence — under the ceiling this service holds one clause to
/// ([`MAX_QUOTED_VALUE`]), which bounds what a refusal of this service carries. A request
/// that omits the member carries no value to read at all.
///
/// A sixth is the VALUE of one submitted `ValidationData` pair, past the maximum an
/// attribute value may have ([`VALIDATION_DATA_OPERATIONS`]): that list is "temporary user
/// attributes that contribute to the outcomes of your pre sign-up Lambda trigger"
/// (`AdminCreateUser.ValidationData` in this service's model), so the pair is handed to the
/// trigger and never stored as an attribute of the account the call creates — and Amazon
/// Cognito is recorded answering such a create 200, with the created `User`, rather than
/// holding a pass-through value to the ceiling a STORED attribute value has. Only that one
/// member of those operations: the same value submitted as a `UserAttributes` pair, which
/// the account does keep, is held to the maximum as before.
///
/// A seventh is the `ClientSecret` an app client's secret create carries
/// ([`ADD_USER_POOL_CLIENT_SECRET`]): "the client secret value you want to use"
/// (that member in this service's model) is stored as the opaque credential it is and
/// compared byte for byte when a client later presents it, so Amazon Cognito does not hold
/// it to the character expression its shape publishes — the same value is accepted at the
/// grant that PRESENTS one ([`GET_CLIENT_TOKEN`] above). A value SHORTER than a client
/// secret may be is served through too, because Amazon Cognito reports that one as the
/// credential it is rather than as a member position
/// ([`crate::state::client_secret_length_defect`], which the handler answers); its declared
/// MAXIMUM keeps the constraint walk's own clause, and a request that omits the member asks
/// for a generated secret instead.
///
/// An eighth is a member this API publishes an EXPRESSION OF ITS OWN for, whatever operation
/// carries it ([`PATTERN_PUBLISHED_FOR`]): such a member is decided by the published
/// expression rather than by the one this model declares for its target shape
/// ([`satisfies_the_published_expression`]), so a value the modelled text refuses and the
/// published text admits is served. Every other constraint on that member still stands, and
/// a value outside the published expression keeps the constraint report — which quotes that
/// same published text. The same holds for a member ONE OPERATION publishes its own grammar
/// for ([`published_constraints::published_expression_admits_the_submitted_value`]): a
/// username carrying a space is answered by the user lookup the administrative delete
/// performs, and an app client id carrying a hyphen by the administrative sign-in's client
/// lookup.
///
/// A ninth is the `Scopes` the machine-to-machine grant asks for ([`SCOPES_MEMBER_PATH`]):
/// "the custom scopes to authorize in the access token … each scope must belong to a
/// resource server in your user pool" (that member in this service's model), and what a
/// grant may ask for is what its app client was PERMITTED — which the handler judges against
/// the pool's resource servers and the client's own allowance — so the list's declared
/// maximum is not what decides such a request. A request past it is served through, and the
/// token it earns authorizes the DISTINCT scopes asked for, a scope named twice being one
/// scope in a token.
///
/// A tenth is an IDENTIFIER one operation resolves against stored resources rather than
/// holding to its declared form ([`IDENTIFIERS_RESOLVED_BY_OPERATION`],
/// [`resolved_rather_than_refused`]): such a value names no stored resource, which is a
/// lookup that resolves nothing rather than a request this API reads as malformed, so it is
/// served through to the handler and answered by that lookup's own
/// `ResourceNotFoundException`.
///
/// An eleventh is the `SourceArn` a pool's `EmailConfiguration` names its Amazon SES sender
/// in ([`POOL_EMAIL_CONFIGURATION_OPERATIONS`], [`EMAIL_SOURCE_ARN_MEMBER_PATH`]): "the
/// Region value of the `SourceArn` parameter must indicate a supported Amazon Web Services
/// Region of your user pool" (that member in this service's model), so Amazon Cognito reads
/// the value as the identity it names and judges the REGION that identity lives in — a value
/// whose Region field names no single Region is outside the Regions the pool may send from
/// exactly as a foreign Region is, and both are refused with the set the pool may name one in
/// ([`crate::state::email_sender_region_refusal`]), which the constraint walk could only
/// report as a member position and an expression. So a value outside the member's expression
/// that still READS as an ARN ([`names_an_arn`]) is served through to the handler, which
/// reads it; a value that is no ARN at all names no identity whose Region could be read and
/// keeps the constraint report, as do the member's declared length bounds, and a request that
/// omits the member names no sender at all.
///
/// A twelfth is the `KmsKeyArn` a pool's `KeyConfiguration` names its customer managed key in
/// ([`POOL_KEY_CONFIGURATION_OPERATIONS`], [`KMS_KEY_ARN_MEMBER_PATH`]): "the Amazon Resource
/// Name (ARN) of the KMS key used for encryption" (that member in this service's model), so
/// Amazon Cognito RESOLVES the key that value names before it stores the configuration and
/// reports a key the Region does not hold as the key it is
/// ([`crate::state::pool_encryption_key::key_absent_message`]) — a sentence naming the resource
/// the service was asked about, where the constraint walk can only state the member position and
/// the bound the value missed. So a value SHORTER than the member's declared minimum that still
/// READS as an ARN ([`names_an_arn`]) is served through to the key lookup, which answers it; a
/// value that is no ARN at all names no key to resolve, and so does a request that omits the
/// member, which names no customer managed key. The member's declared EXPRESSION and its
/// declared MAXIMUM keep the constraint walk's own clause, as the client secret's maximum does
/// above.
fn served_despite(operation: &str, violation: &Violation, echo: &SubmittedEcho) -> bool {
    satisfies_the_published_expression(violation, echo)
        || resolved_rather_than_refused(operation, violation)
        || published_constraints::published_expression_admits_the_submitted_value(
            operation, violation, echo,
        )
        || (DOMAIN_ADDRESSING_OPERATIONS.contains(&operation)
            && violation.path == DOMAIN_MEMBER_PATH
            && matches!(violation.kind, ViolationKind::Pattern(_)))
        || (operation == GET_CLIENT_TOKEN
            && violation.path == SECRET_MEMBER_PATH
            && matches!(
                violation.kind,
                ViolationKind::Pattern(_) | ViolationKind::MinLength(_)
            ))
        || (operation == GET_CLIENT_TOKEN
            && violation.path == SCOPES_MEMBER_PATH
            && matches!(violation.kind, ViolationKind::MaxLength(_)))
        || (TAGGING_OPERATIONS.contains(&operation)
            && violation.path == RESOURCE_ARN_MEMBER_PATH
            && matches!(
                violation.kind,
                ViolationKind::Pattern(_)
                    | ViolationKind::MinLength(_)
                    | ViolationKind::MaxLength(_)
            ))
        || (operation == LIST_USER_POOL_CLIENTS
            && violation.path == MAX_RESULTS_MEMBER_PATH
            && matches!(violation.kind, ViolationKind::MinValue(_)))
        || (ATTRIBUTE_UPDATE_OPERATIONS.contains(&operation)
            && matches!(violation.kind, ViolationKind::MaxLength(_))
            && states_a_submitted_attribute_value(&violation.path, USER_ATTRIBUTES_MEMBER_PATH))
        || (VALIDATION_DATA_OPERATIONS.contains(&operation)
            && matches!(violation.kind, ViolationKind::MaxLength(_))
            && states_a_submitted_attribute_value(&violation.path, VALIDATION_DATA_MEMBER_PATH))
        || (operation == ADD_USER_POOL_CLIENT_SECRET
            && violation.path == CLIENT_SECRET_MEMBER_PATH
            && matches!(
                violation.kind,
                ViolationKind::Pattern(_) | ViolationKind::MinLength(_)
            ))
        || (POOL_EMAIL_CONFIGURATION_OPERATIONS.contains(&operation)
            && violation.path == EMAIL_SOURCE_ARN_MEMBER_PATH
            && matches!(violation.kind, ViolationKind::Pattern(_))
            && names_an_arn(echo))
        || (POOL_KEY_CONFIGURATION_OPERATIONS.contains(&operation)
            && violation.path == KMS_KEY_ARN_MEMBER_PATH
            && matches!(violation.kind, ViolationKind::MinLength(_))
            && names_an_arn(echo))
}

/// Whether `echo` renders a value that READS as an Amazon Resource Name: the tree's one ARN
/// parse answers it ([`service_common::arn::parse`]), so what counts as one here is what
/// counts as one everywhere else.
///
/// For a member whose value this service reads as the resource it names rather than holding to
/// the expression its shape declares: that reading is available only for a value an ARN can be
/// read out of, so a value the walk declined to render, and one that is no ARN at all, keep the
/// constraint report.
fn names_an_arn(echo: &SubmittedEcho) -> bool {
    match echo {
        SubmittedEcho::Rendered(submitted) => {
            ::service_common::arn::parse(submitted).is_some()
        }
        _ => false,
    }
}

/// Whether `path` is the position of the VALUE of one entry of the attribute list submitted
/// under `member`, whatever position in the list that entry sat at.
///
/// Read off the path's two ends — the member the list arrived in and the member of the
/// entry the value sat in — so the element's own 1-based position and the collection step
/// between them belong to the framework's spelling rather than to this rule. Both lists this
/// is asked about are `AttributeListType`s, so one reading serves either member.
fn states_a_submitted_attribute_value(path: &str, member: &str) -> bool {
    let mut segments = path.split('.');
    segments.next() == Some(member) && segments.next_back() == Some(ATTRIBUTE_VALUE_MEMBER_PATH)
}

impl<O> WithSubmittedValues<O>
where
    O: Operation + ErasedOperation,
{
    /// Serve a request the model's own constraints would refuse and Amazon Cognito answers
    /// ([`served_despite`]), or `None` when its body is not one this protocol can read at
    /// all — which the framework's own sequence then answers in its own envelope.
    ///
    /// The framework's centralized sequence validates EVERY modelled constraint between
    /// deserializing and handling, with no seam to leave one of them out, so the steps
    /// around that check are taken here instead: the protocol's own deserializer, the
    /// operation's own handler and the protocol's own serializer, each called rather than
    /// reimplemented, so the body, the status and the error wording stay the ones every
    /// other request of this service gets.
    ///
    /// ONE thing that sequence owns is NOT taken: its telemetry — the recording timer, the
    /// in-flight guard and the failure classification
    /// (`vendor/smithy-server-runtime/src/operation.rs`) — because none of it is reachable
    /// from here. A request served this way is therefore invisible to a collecting client,
    /// which is the cost of having no seam to skip one violation; the structural fix is such
    /// a seam in that frozen crate, and until it exists this is the narrower loss (one
    /// member of one operation) than answering a request Amazon Cognito serves with a
    /// refusal.
    async fn served(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> Option<RtResponse> {
        // Each protocol borrow is taken, used and dropped inside one statement:
        // `&dyn ErasedServiceDefinition` is not `Sync`, so holding one across the await
        // below would make this future non-`Send`.
        let input = {
            let protocol = wire_protocol(svc);
            let mut deserializer = protocol.deserialize_input(req, O::INPUT_SCHEMA).ok()?;
            <O::Input as DeserializableStruct>::deserialize(&mut *deserializer).ok()?
        };
        let answered = self.operation.handle(input, ctx).await;
        // The two renderings are handed to ONE non-generic body as the trait object and the
        // schema the serializer asks for, so the rendering and the framework's own fallback
        // are compiled once for this service instead of once per operation.
        let rendered = match &answered {
            Ok(output) => Rendering::Output(output, O::OUTPUT_SCHEMA, O::NAME, O::SUCCESS_STATUS),
            Err(error) => Rendering::Error(
                error.as_serializable(),
                error.variant_schema(),
                error.shape_name(),
                error.http_status(),
            ),
        };
        Some(serialized(svc, req, rendered))
    }
}

/// What a request this service SERVED past the framework's own sequence is rendered from:
/// the output and the schema, name and status its success is serialized under, or the fault
/// shape and the schema, name and status its refusal is.
///
/// Both arrive as the trait object the serializer takes plus the schema beside it, so the body
/// that renders them ([`serialized`]) names no operation type.
enum Rendering<'a> {
    Output(
        &'a dyn ::aws_smithy_schema::serde::SerializableStruct,
        &'static ::aws_smithy_schema::Schema,
        &'static str,
        u16,
    ),
    Error(
        &'a dyn ::aws_smithy_schema::serde::SerializableStruct,
        &'a ::aws_smithy_schema::Schema,
        &'a str,
        u16,
    ),
}

/// `rendering` as this service's own protocol writes it, with the framework's own rendering of
/// a protocol failure where it cannot be written at all.
///
/// Split out of the per-operation body above: nothing here is about the input or output TYPE
/// the answer was carried in, so one copy serves every operation of this service instead of one
/// copy per operation — which is what keeps the compiled size of a binary linking this crate a
/// count of its services rather than of their operations.
fn serialized(svc: &dyn Service, req: &RtRequest, rendering: Rendering<'_>) -> RtResponse {
    let protocol = wire_protocol(svc);
    let written = match rendering {
        Rendering::Output(output, schema, name, status) => {
            protocol.serialize_output(output, schema, name, status)
        }
        Rendering::Error(detail, schema, name, status) => {
            protocol.serialize_error(detail, schema, name, status)
        }
    };
    written.unwrap_or_else(|failed| svc.definition().framework_error_response(failed, req))
}

/// The wire protocol a response of this service is rendered with: the one this service
/// overrides the model's with ([`EmulatedService::override_protocol`]), as the framework's
/// own sequence resolves it.
fn wire_protocol(svc: &dyn Service) -> &dyn ServerHttpProtocol {
    svc.override_protocol()
        .unwrap_or_else(|| svc.definition().protocol())
}

/// The violations this service REFUSES on, each with its echo, the same violations without
/// the echoes, and whether any violation is one this service SERVES despite the framework's
/// own sequence refusing it.
///
/// Split out of the per-operation body below so it is compiled ONCE for every operation of
/// this service rather than once per operation: nothing here is about the input TYPE the
/// request was carried in — the walk and the published-expression readings that are hand it
/// their violations.
///
/// `published` are the violations no walk reported ([`refused_by_the_published_expression`]
/// and its siblings), each carrying the submitted text it was refused for, so each is
/// rendered exactly like one the walk did report.
fn refusing_and_served(
    operation: &str,
    collected: Vec<(Violation, SubmittedEcho)>,
    published: Vec<Violation>,
) -> (bool, Vec<(Violation, SubmittedEcho)>, Vec<Violation>) {
    // A violation this service does not refuse on is left out of the refusal and noted,
    // because the framework's own sequence WOULD refuse it.
    let served = collected
        .iter()
        .any(|(violation, echo)| served_despite(operation, violation, echo));
    let refusing: Vec<(Violation, SubmittedEcho)> = collected
        .into_iter()
        .filter(|(violation, echo)| !served_despite(operation, violation, echo))
        .chain(published.into_iter().map(|violation| {
            let submitted = violation.value.clone().unwrap_or_default();
            (violation, SubmittedEcho::Rendered(submitted))
        }))
        .collect();
    // Read off the violations this service REFUSES on, as the MODEL stated them and before
    // the clause renderings requote the expression: the prose quotes the pattern a whole
    // domain name must match, anchors included.
    let refusing_violations: Vec<Violation> = refusing
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    (served, refusing, refusing_violations)
}

/// The sentence this endpoint answers IN PLACE OF a constraint report, with the error code it
/// travels under — or `None` where the refusal is the report itself.
///
/// A request that names no pool to work on is answered by the null check that pool resolution
/// opens with, which is ahead of every clause about a member; the sentences stated in place of
/// a report follow it ([`scope_quota_sentence`], the attribute-value ceiling the caller
/// computed at the request's own input type, [`domain_name_prose`]), each only for a request
/// refused for that rule and nothing else.
///
/// Non-generic for the reason [`refusing_and_served`] is: only the ceiling sentence is read
/// from the request at its input type, and it arrives here already read.
fn stated_prose(
    operation: &str,
    refusing: &[(Violation, SubmittedEcho)],
    refusing_violations: &[Violation],
    attribute_ceiling: Option<String>,
) -> Option<(&'static str, String)> {
    absent_user_pool_id_sentence(refusing_violations.iter())
        .map(|sentence| (INVALID_PARAMETER_EXCEPTION, sentence))
        .or_else(|| {
            scope_quota_sentence(refusing_violations)
                .map(|sentence| (scope_quota_code(operation), sentence))
        })
        .or_else(|| attribute_ceiling.map(|sentence| (INVALID_PARAMETER_EXCEPTION, sentence)))
        .or_else(|| domain_name_prose(refusing).map(|sentence| (INVALID_PARAMETER_EXCEPTION, sentence)))
}

/// The violations the refusal states, each with its clause rendered the way this endpoint
/// renders one ([`quoting_the_submitted_value`], and [`withholding_an_absent_marked_member`]
/// for a marked member the request left out), in the order this endpoint states its clauses
/// ([`in_stated_clause_order`]) — which is the order the refusal reports them in as well, so
/// one request's clauses cannot be ordered one way here and another there.
///
/// Non-generic for the reason [`refusing_and_served`] is: `schema` is the operation's own
/// input schema, read as a value.
fn stated_violations(
    operation: &str,
    schema: &::aws_smithy_schema::Schema,
    req: &RtRequest,
    refusing: Vec<(Violation, SubmittedEcho)>,
) -> Vec<Violation> {
    in_stated_clause_order(
        operation,
        &quoting_submitted_maps(
            refusing
                .into_iter()
                .map(|(violation, echo)| {
                    quoting_the_submitted_value(
                        operation,
                        withholding_an_absent_marked_member(schema, violation),
                        echo,
                    )
                })
                .collect::<Vec<Violation>>(),
            req,
            in_hashed_entry_order,
        ),
    )
}

/// The response this endpoint refuses `req` with, or `None` where there is nothing left to
/// refuse.
///
/// The framework renders the refusal in this service's own envelope; the one thing it does not
/// state on an awsJson error is the error shape in `x-amzn-errortype`, which this service
/// answers on EVERY error, so the code chosen here names it there too (see [`error_wire`]).
///
/// Non-generic for the reason [`refusing_and_served`] is: the refusal is rendered from the
/// service's definition and the violations, neither of which is about the input type.
fn refusal_answer(
    svc: &dyn Service,
    req: &RtRequest,
    prose: Option<(&'static str, String)>,
    refused: Vec<Violation>,
    grouped: &::std::collections::HashMap<String, String>,
) -> Option<RtResponse> {
    let (code, message) = prose.or_else(|| {
        stated_report(&refused, grouped).map(|message| (INVALID_PARAMETER_EXCEPTION, message))
    })?;
    Some(error_wire::naming_the_error_shape(
        svc.definition().refusal_response(
            ProtocolError::Invalid(refused),
            Some(Refused {
                code: code.to_string(),
                message,
            }),
            req,
        ),
        code,
    ))
}

/// The readings of one request that can only be made AT THE OPERATION'S OWN INPUT TYPE,
/// handed over as function pointers.
///
/// A body generic in the operation is compiled once per operation of this service, and the
/// workspace's one integration-test target links every service crate unoptimised, where
/// nothing is inlined away. So the pre-handler refusal keeps the shape this service's
/// collecting helpers already keep ([`refusing_and_served`] states it): what is genuinely per
/// operation is the operation's NAME, its input SCHEMA and the readings taken at that input
/// type, and everything done WITH them is one non-generic body
/// ([`refusal_before_the_handler`]) reached through this struct.
struct SubmittedValueSeams {
    /// The operation's own name, which every clause rule of this endpoint is keyed by.
    operation: &'static str,
    /// Its input schema, read as a value.
    input_schema: &'static ::aws_smithy_schema::Schema,
    /// The collecting walk over the request at that input type.
    collected: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(Violation, SubmittedEcho)>,
    /// The violations no walk reports, which this API publishes its own grammar or maximum
    /// for ([`published_violations`]).
    published: fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>,
    /// The attribute-value ceiling sentence ([`attribute_value_ceiling_sentence`]).
    attribute_ceiling: fn(&dyn ServerHttpProtocol, &RtRequest, &[Violation]) -> Option<String>,
    /// The clause a constraint broken by a COLLECTION's elements or values is stated with
    /// ([`collection_constraints`]).
    grouped: fn(
        &dyn ServerHttpProtocol,
        &RtRequest,
        &[Violation],
    ) -> ::std::collections::HashMap<String, String>,
}

impl SubmittedValueSeams {
    /// The seams of `O`: the one body generic in the operation behind this endpoint's
    /// pre-handler refusal, which stores those readings and does nothing else.
    fn of<O: Operation>() -> Self {
        Self {
            operation: O::NAME,
            input_schema: O::INPUT_SCHEMA,
            collected: collected_violations::<O>,
            published: published_violations::<O>,
            attribute_ceiling: attribute_value_ceiling_sentence::<O>,
            grouped: collection_constraints::stated_clauses::<O>,
        }
    }
}

/// The collecting walk over `req` at `O`'s input type, with the echo ceilings this endpoint
/// states ([`MAX_ECHO_POSITIONS`] and `MAX_QUOTED_VALUE`), beside the violations that walk's own
/// engine cannot report: a value outside the ASCII sets the engine Amazon Cognito validates with
/// means by a declared expression's SHORTHAND classes
/// ([`violations_outside_the_ascii_shorthand_classes`]).
///
/// Those arrive in the same pairs the walk's own violations do, so they are stated, ordered and
/// SERVED by the one rule this endpoint applies to a `@pattern` violation ([`served_despite`]):
/// a member this service answers from a lookup rather than refusing for its form — the client
/// secret a caller supplies is one — is answered alike whichever reading of that member's
/// expression refused the value.
///
/// The shorthand reading is taken over the operation's own input schema with no nested shape
/// named: a member whose expression states a shorthand class is a member of an operation's input
/// or an element of one of its collections throughout this model, and a position inside a nested
/// structure is out of a walk over the input schema's reach (the shared module states that
/// limit).
fn collected_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    let mut collected = refusing_violations_with_declared_echoes_quoting_up_to::<O>(
        protocol,
        req,
        MAX_ECHO_POSITIONS,
        MAX_QUOTED_VALUE,
    );
    collected.extend(violations_outside_the_ascii_shorthand_classes::<O>(
        protocol, req, &[],
    ));
    collected
}

/// The other half of the published-expression rule: a value this model's own `@pattern`
/// admitted and the expression this API publishes for that member refuses
/// ([`refused_by_the_published_expression`], and
/// [`published_constraints::refused_by_the_published_expression`] for the members one
/// OPERATION publishes its own grammar for), beside the published pagination maximum
/// ([`refused_by_the_published_maximum`]) and the class Amazon Cognito holds a pool's invite
/// message template to ([`invite_message_template::refused_invite_messages`]).
///
/// The walk reports nothing about such a value, so each violation is collected here and
/// rendered exactly like one the walk did report.
fn published_violations<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    refused_by_the_published_expression::<O>(protocol, req)
        .into_iter()
        .chain(refused_by_the_published_maximum(O::NAME, req))
        .chain(published_constraints::refused_by_the_published_expression::<O>(protocol, req))
        .chain(invite_message_template::refused_invite_messages::<O>(
            protocol, req,
        ))
        .collect()
}

/// The response this endpoint refuses `req` with BEFORE the operation runs, and whether the
/// walk collected a violation this service does not refuse on — which the framework's own
/// sequence would refuse, so the operation serves such a request itself.
///
/// Non-generic for the reason [`refusing_and_served`] is: every reading made at the
/// operation's own input type arrives through `seams`, and what is done with them is the same
/// code whichever operation was asked.
fn refusal_before_the_handler(
    svc: &dyn Service,
    req: &RtRequest,
    seams: &SubmittedValueSeams,
) -> (Option<RtResponse>, bool) {
    // The protocol is read, used and dropped inside this body, which holds no await: `&dyn
    // ErasedServiceDefinition` is not `Sync`, so a caller holding it across one would make
    // its future non-`Send`.
    let protocol = svc.definition().protocol();
    let collected = (seams.collected)(protocol, req);
    let published = (seams.published)(protocol, req);
    let (served, refusing, refusing_violations) =
        refusing_and_served(seams.operation, collected, published);
    // The one sentence of the three below that is read from the REQUEST at its own input
    // type, so it is taken here and handed to the wording.
    let attribute_ceiling = (seams.attribute_ceiling)(protocol, req, &refusing_violations);
    // The `@length` of a map's KEY is read in front of the operation too, so a key outside
    // its shape's bounds is reported before the operation judges anything about the resource
    // the request names. It is the WHOLE refusal, so it is stated only for a request the walk
    // refused for nothing else — a request that also broke a reported member's rule keeps
    // that report, rather than trading a clause about the member for one about the key.
    let prose = stated_prose(
        seams.operation,
        &refusing,
        &refusing_violations,
        attribute_ceiling,
    )
    .or_else(|| {
        refusing_violations
            .is_empty()
            .then(|| map_key_bounds::stated_refusal(seams.input_schema, req))
            .flatten()
            .map(|sentence| (INVALID_PARAMETER_EXCEPTION, sentence))
    });
    let refused = stated_violations(seams.operation, seams.input_schema, req, refusing);
    // A constraint one of a COLLECTION's elements or values broke is stated at that
    // collection, with the whole set the element or value shape declares — which needs the
    // request the collection was carried in, so it is read here rather than in the refusal
    // seam.
    let grouped = (seams.grouped)(protocol, req, &refused);
    (refusal_answer(svc, req, prose, refused, &grouped), served)
}

impl<O> ErasedOperation for WithSubmittedValues<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Everything this endpoint refuses ahead of the operation is ONE non-generic
            // body, reached through the readings only the operation's own input type can make
            // ([`SubmittedValueSeams`]).
            let (refusal, served) =
                refusal_before_the_handler(svc, req, &SubmittedValueSeams::of::<O>());
            if let Some(response) = refusal {
                return response;
            }
            // Nothing left to refuse. A request carrying a violation this service serves
            // is served HERE, because the framework's own sequence would refuse it; every
            // other request goes through that sequence unchanged.
            if served {
                if let Some(response) = self.served(svc, req, ctx).await {
                    return response;
                }
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry: what is
        // handed back is the shared `RequestIdEnvelopeDefinition`, which reads identity,
        // protocol and the routing table straight off that entry and adds the request-id
        // header to the three error renderers (see the module docs).
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // This service speaks `awsJson1_1` and several of its operations are called
        // with NO SigV4 credentials — `InitiateAuth`, `SignUp`, `ConfirmSignUp`,
        // `ForgotPassword`, `RespondToAuthChallenge` and the rest of the sign-in
        // surface carry `@optionalAuth`, since a client has no credentials until it
        // has signed in. The framework resolves a routing key from the SigV4
        // credential scope FIRST and from `X-Amz-Target` only when there is no scope,
        // and those two carry different names: the scope carries the signing name
        // (`cognito-idp`), the target carries the model's service shape name
        // (`AWSCognitoIdentityProviderService.<Operation>`). Claiming the signing name
        // alone therefore serves every SIGNED call and leaves every unsigned one
        // unclaimed, which the router answers `UnknownService` — the service is
        // mounted, but nothing claims the request.
        //
        // Both names address this one endpoint, so both are its routing keys, and the
        // framework's own resolver still decides which one a given request resolves
        // to: a request signed for ANOTHER service resolves to that service's signing
        // name and is not claimed here however it is addressed. This service's signing
        // name is its own, so the claim needs no further discriminator.
        //
        // Both halves are read with the framework's OWN readers
        // (`emulator_server`), which is all this service needs: its published target
        // prefix is a single Smithy identifier, so the segment before the first dot
        // that `service_from_target` reads IS the service shape's name. A service whose
        // published prefix is a fully qualified Coral name carries dots of its own and
        // needs `service_common::rpc_target`'s reading of the LAST prefix segment
        // instead — that is what the CloudTrail and CodeConnections crates claim
        // through, and where this rule belongs for them.
        routes_to_signing_name(parts, self.entry.identity().signing_name())
            || unsigned_target_names_shape(parts, self.entry.identity().shape_id())
            // The hosted UI logo image this service hands out a locator for
            // (`UICustomizationType.ImageUrl`) is fetched by an anonymous
            // browser, with no credential scope and no `X-Amz-Target` to name
            // this service by — only the path this service itself published. A
            // GET of exactly that path is therefore claimed here, so the image
            // is reachable at the URL this service reported; every other path
            // still needs one of the two routing keys above.
            || (parts.method == http::Method::GET
                && hosted_logo_route(&parts.uri.to_string()).is_some())
            // The stylesheet of a level of a pool is fetched by the same
            // anonymous browser, at the path `UICustomizationType.CSSUrl`
            // published for it, so a GET of exactly that path is claimed here
            // too.
            || (parts.method == http::Method::GET
                && hosted_css_route(&parts.uri.to_string()).is_some())
            // A pool's well-known documents are fetched by whatever verifier or
            // relying party holds a token this service minted, or bootstraps
            // from the pool's discovery document, which follows the token's
            // `iss` claim to `<iss>/.well-known/...` — anonymously, with no
            // credential scope and no `X-Amz-Target`, and at the endpoint the
            // issuer names, which is the endpoint the token's holder reached
            // this service on. A GET of exactly those paths is therefore claimed
            // here too, so each document resolves wherever the issuer announced
            // it rather than only at this service's published AWS host.
            || (parts.method == http::Method::GET
                && well_known_route(&parts.uri.to_string()).is_some())
            // The CSV upload target of a user import job
            // (`UserImportJobType.PreSignedUrl`) is NOT claimed here: it is "the
            // Amazon S3 pre-signed URL for CSV upload", an address of the OBJECT
            // STORE this emulator serves, so the store claims and verifies that
            // write and holds the object the import then reads
            // (`crate::state::user_import_upload`).
            // A CORS PREFLIGHT of this API is sent by a browser before it makes any
            // call to the endpoint: unsigned, with no `X-Amz-Target` to name this
            // service by (it is asking whether that very header may be SENT), and
            // addressed to the path the call it precedes is posted to. Nothing in it
            // names a service, so the framework resolves no routing key for it and no
            // service would claim it; a preflight that reaches this emulator on no
            // routing key at all is this endpoint's, because the answer is this
            // endpoint's own standing statement about the API it shares and consults
            // no state ([`cors_preflight`]). A preflight whose routing key DOES name a
            // service is claimed by the clause above when that service is this one,
            // and is left to that service when it is another.
            //
            // Except at an address this emulator PUBLISHED for another service's resource
            // data plane: a preflight names no service, and nobody can read one off a
            // `host:port`, so the register that service recorded the address in is what says
            // whose request it is
            // (`service_common::published_data_planes::answered_by_another_service`). The
            // plane at such an address answers the preflight of its OWN resource — an HTTP
            // api's own endpoint answers one from the api's `CorsConfiguration` — and a
            // second claimant on it leaves the front door answering a routing failure in
            // place of that answer.
            || (cors_preflight::asks_a_cors_question(parts)
                && smithy_server_runtime::resolve_route_key(parts).is_none()
                && !::service_common::published_data_planes::answered_by_another_service(
                    &*self.engine,
                    parts,
                    self.entry.identity().signing_name(),
                ))
            // The OAuth2 endpoints of a pool's hosted authorization server — its token,
            // user-info and revocation endpoints — are called by whatever client holds a
            // token or a credential of an app client of that pool: anonymously as far as
            // SigV4 is concerned, with no `X-Amz-Target`, at the paths the pool's own
            // discovery document announces ([`oauth2`]). A request to exactly one of
            // those paths is therefore claimed here, so each endpoint answers where the
            // document said it would.
            || oauth2::is_endpoint(parts)
            // The BROWSER-facing endpoints of the same hosted authorization server — the
            // authorization endpoint, the managed sign-in pages, the sign-out endpoint and
            // the error page — are visited by a browser following the addresses this service
            // itself published: unsigned, with no `X-Amz-Target`, at the paths the pool's
            // discovery document announces and the paths these pages redirect to
            // ([`hosted_ui`]). A request to exactly one of those paths is therefore claimed
            // here too.
            || hosted_ui::claims(&*self.engine, parts)
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — recorded as a management event of
        // this service ([`management_events`]) and, inside that, wrapped in
        // [`WithSubmittedValues`] so a constraint refusal states the value the caller
        // submitted rather than the framework's summary of it, in
        // [`iam_authorization::IamAuthorized`] so a caller IAM does not allow is refused
        // before the operation reads or writes anything, in [`BehindWebAcl`] so
        // the web ACL in front of the pool decides the request first, and in
        // [`RequestIdReportingOperation::header`] so whatever of those layers answers, the
        // response names the request it answered. A key the model does not
        // name resolves to `None` here exactly as it does in the generated table (the two
        // non-modelled GET routes below are among them), so the router's routing-error
        // path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.audited.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // Amazon Cognito states a request that breaks a modelled rule — an
        // absent required member, a value outside an enumerated set, a length or
        // range violation — as `InvalidParameterException`, the 400 every
        // operation of this service declares for a bad parameter (OPERATIONS.md
        // lists `InvalidParameterException (HTTP 400)` on each one). The
        // framework's generic `ValidationException` is not a code this service
        // models, and a client branches on the code, so only the code changes
        // here: the message stays the framework's own rendering of the
        // violations, which already names the member and the constraint it
        // missed.
        //
        // [`WithSubmittedValues`] answers a refusal it could collect before the walk
        // reaches here, which is every refusal of a request this protocol could read;
        // this seam remains for the rest (a body the codec cannot open at all), so one
        // request that breaks a modelled rule is never worded two ways.
        match refusal {
            Refusal::Invalid(violations) => {
                // The requirement rendering is the same one the wrapper states
                // ([`requirement_as_stated`]), so one request's expression cannot be
                // quoted two ways and one enum's set cannot be listed two ways; the clause
                // ORDER is read the same way too ([`in_stated_clause_order`]), so a member's
                // expression is not reported before its bounds here and after them there —
                // and the sentences a request naming no pool, or asking for more allowed
                // OAuth scopes than a pool admits, earn are the same ones
                // ([`absent_user_pool_id_sentence`], [`scope_quota_sentence`]), so neither
                // refusal is worded one way here and another there. The COLLECTION a
                // grouped clause quotes is the one thing this seam cannot state: it is
                // handed the violations alone and never the request, so a clause about a
                // collection's element keeps the framework's own.
                let message = absent_user_pool_id_sentence(violations.iter())
                    .or_else(|| scope_quota_sentence(violations))
                    .unwrap_or_else(|| {
                        let violations: Vec<Violation> = in_stated_clause_order(
                            REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED,
                            &violations
                                .iter()
                                .map(|violation| {
                                    requirement_as_stated(
                                        REFUSED_BEFORE_AN_OPERATION_WAS_RESOLVED,
                                        violation,
                                    )
                                })
                                .collect::<Vec<Violation>>(),
                        );
                        stated_report(&violations, &::std::collections::HashMap::new())
                            .unwrap_or_else(|| "invalid request".to_string())
                    });
                Some(Refused {
                    code: INVALID_PARAMETER_EXCEPTION.to_string(),
                    message,
                })
            }
            // An unauthenticated caller is refused by the emulator's own layer rather than
            // by this service, and what this seam is handed cannot tell WHICH credential
            // failure it was, so the class is named where both the layer's verdict and the
            // request's presentation are in view ([`unsigned_request`]).
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation. A user-pool endpoint serves routes this service's
        // Smithy model does not describe. The first two are the WELL-KNOWN
        // documents a pool publishes under its token issuer: its JSON Web Key
        // Set at `/<UserPoolId>/.well-known/jwks.json`, which every verifier of
        // a Cognito token fetches to check the token's signature under the
        // algorithm the key set itself names, and its OpenID Connect discovery
        // document at `/<UserPoolId>/.well-known/openid-configuration`, which
        // every relying party reads the pool's endpoints, its signing algorithm
        // and the location of that key set from (Amazon Cognito Developer Guide,
        // "Verifying a JSON web token"). Both carry only PUBLIC values and AWS
        // serves them unauthenticated, which is what this seam gives: the router
        // consults it before it authenticates anything, so an anonymous GET
        // reaches each document the same way it does on AWS. The third is the
        // classic hosted UI logo image of one level of a pool, which
        // `UICustomizationType.ImageUrl` locates for an anonymous browser to
        // fetch. Every other unrouted request keeps the framework's
        // protocol-correct refusal.
        //
        // What belongs in this seam at all is decided by WHO the caller is: it serves the
        // requests whose caller is not a SigV4 principal and so presents no signature this
        // emulator's front door could verify — the anonymous documents above, and the
        // pool's OAuth2 endpoints, whose caller authenticates with the credential the
        // OAuth2 specifications define for them and which [`oauth2`] itself verifies (see
        // the module docs, and the clause below). A request from a SigV4 principal is
        // served as an operation instead, which is what makes the router verify it.
        //
        // The CORS PREFLIGHT a browser sends before any call to this API is answered
        // FIRST: it names no modelled operation (it is asking whether the very header
        // that names one may be sent), it is unsigned, and its answer is this
        // endpoint's own standing statement about the API it shares — so it is decided
        // from the request alone, before any route of a stored resource is resolved,
        // and it reads no state.
        if let Some(answered) = cors_preflight::answer(req) {
            return Some(answered);
        }
        // The OAuth2 endpoints of a pool's domain, which the pool's discovery document
        // announces and no routing key of this model names: the token endpoint's grants,
        // the claims of the user whose access token a request presents, and the
        // revocation of a sign-in ([`oauth2`]).
        //
        // Their caller is not a SigV4 principal and presents no signature this emulator's
        // front door could verify: it authenticates with the credential the OAuth2
        // specifications define for the endpoint it calls — the app client's own secret at
        // the token and revocation endpoints, the bearer access token at the user-info
        // endpoint. Each is REQUIRED, and [`oauth2`] verifies it before it answers
        // anything, refusing a request that presents none or presents one this pool does
        // not accept with the `401` and the `WWW-Authenticate` challenge of that scheme.
        // So the credential of this plane is checked by the module that owns the plane,
        // which is where the only credential it has is intelligible; the module docs above
        // state the rule.
        if let Some(answered) = oauth2::answer(&*self.engine, &self.credentials, req) {
            return Some(answered);
        }
        // The BROWSER-facing endpoints of the same hosted authorization server, which the same
        // document announces and no routing key of this model names: the authorization
        // endpoint's grants, the managed sign-in pages that authenticate the user authorizing
        // one, the sign-out endpoint and the error page ([`hosted_ui`]).
        //
        // Their caller is a BROWSER rather than a SigV4 principal: it presents the user's own
        // credential to the sign-in page and the session that sign-in established afterwards,
        // neither of which this emulator's front door could verify, and the module that owns
        // the plane verifies both before it issues any grant.
        if let Some(answered) = hosted_ui::answer(&*self.engine, req) {
            return Some(answered);
        }
        // The CSV upload target of a user import job is NOT answered here: it is an
        // address of the OBJECT STORE this emulator serves, which claims and verifies that
        // write itself (`crate::state::user_import_upload`), so a request that reaches
        // this seam named no route of this endpoint at all.
        if req.method() != "GET" {
            return None;
        }
        let state = crate::state::service_state(&*self.engine)?;
        if let Some((user_pool_id, client_id)) = hosted_logo_route(req.uri()) {
            // A path naming no stored image is not this route: it falls through
            // to the framework's refusal rather than answering an empty body.
            // Rendering the STORED bytes is a pure read.
            let image = {
                let guard = state.lock();
                guard.pool(user_pool_id)?.hosted_logo(client_id)?.to_vec()
            };
            let media_type = logo_media_type(&image);
            let mut response = aws_smithy_runtime_api::http::Response::new(
                aws_smithy_runtime_api::http::StatusCode::try_from(200).ok()?,
                ::aws_smithy_types::body::SdkBody::from(image),
            );
            response.headers_mut().insert("content-type", media_type);
            return Some(response);
        }
        if let Some((user_pool_id, client_id, css_version)) = hosted_css_route(req.uri()) {
            // A path naming no stored stylesheet of that level AT THAT VERSION
            // is not this route: it falls through to the framework's refusal
            // rather than answering an empty document. Rendering the STORED
            // document is a pure read.
            let css = {
                let guard = state.lock();
                guard
                    .pool(user_pool_id)?
                    .hosted_css(client_id, css_version)?
                    .to_string()
            };
            let mut response = aws_smithy_runtime_api::http::Response::new(
                aws_smithy_runtime_api::http::StatusCode::try_from(200).ok()?,
                ::aws_smithy_types::body::SdkBody::from(css),
            );
            // The document is "a plaintext CSS file"
            // (`SetUICustomization.CSS`), which is the media type a browser
            // applies a stylesheet from.
            response
                .headers_mut()
                .insert("content-type", "text/css; charset=utf-8");
            return Some(response);
        }
        let (user_pool_id, document) = well_known_route(req.uri())?;
        let rendered = {
            let guard = state.lock();
            // A path naming no stored pool IS this route — the pool id has the
            // form this service mints one in, so the request addressed a pool of
            // this emulator — and the endpoint answers for the pool that does
            // not exist rather than letting the request fall through to the
            // router's "no service claimed this request" refusal. Rendering a
            // stored document is a pure read: no key is generated here, and
            // nothing is written.
            let Some(pool) = guard.pool(user_pool_id) else {
                let refusal = ::serde_json::json!({
                    "message": crate::state::user_pool_not_found_message(user_pool_id),
                });
                return json_response(404, &refusal.to_string());
            };
            match document {
                WellKnownDocument::KeySet => pool.jwks(),
                // The discovery document names its issuer and every endpoint
                // under it, which is the base THIS request dereferenced the
                // document at: a provider states the prefix its document was
                // fetched under as that document's own issuer, and a relying
                // party checks that identity before it reads anything else.
                WellKnownDocument::OpenIdConfiguration => {
                    let base = pool.document_base_addressed_at(
                        ::service_common::data_plane_addressing::addressed_authority(
                            req.uri(),
                            req.headers().get(::http::header::HOST.as_str()),
                        ),
                    );
                    pool.openid_configuration(&base)
                }
            }
        };
        json_response(200, &rendered.to_string())
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model-derived protocol is `awsJson1_1`, and so is this one: it delegates
        // routing, request deserialization and the success body to the framework's own
        // `awsJson1_1`, and differs only in how an ERROR is answered — the status every
        // refusal of the caller carries and the `x-amzn-errortype` naming its error
        // shape, both of this endpoint's recorded wire. See [`error_wire`] for the rule.
        Some(&self.protocol)
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}

/// A JSON document answered on one of this endpoint's non-modelled routes:
/// `status` with `body` and the media type the body is in.
///
/// The shared rendering ([`::service_common::openid_discovery::json_response`]), which every
/// endpoint of this emulator that publishes such a document answers through, plus the one
/// header a BROWSER needs to read what it answers.
///
/// A pool's well-known documents are fetched CROSS-ORIGIN: a relying party running in a page
/// reads the pool's discovery document and then the key set its `jwks_uri` names, from an
/// origin of its own, and a browser hands such a response to the page only when it carries
/// `Access-Control-Allow-Origin`. The documents carry only PUBLIC values and are served
/// unauthenticated, so the origin they are shared with is every origin — the one value this
/// endpoint already answers its CORS preflight with ([`cors_preflight::ALLOW_ORIGIN`]), so
/// the preflight of such a fetch and the fetch itself cannot disagree about who may read it.
///
/// `None` only for a status that is not a valid HTTP status code, which the two
/// callers' literals are not.
fn json_response(status: u16, body: &str) -> Option<aws_smithy_runtime_api::http::Response> {
    let mut response = ::service_common::openid_discovery::json_response(status, body)?;
    response
        .headers_mut()
        .insert(cors_preflight::ALLOW_ORIGIN_HEADER, cors_preflight::ALLOW_ORIGIN);
    Some(response)
}

/// The `UserPoolId` and the document a request path of the form
/// `/<UserPoolId>/.well-known/<document>` addresses, and `None` for every other
/// path.
///
/// These are the well-known documents a user-pool endpoint publishes under a
/// pool's token issuer, which is `<endpoint>/<UserPoolId>` — exactly as the `iss`
/// claim of a token this service issued states it. The reading is the shared one
/// ([`::service_common::openid_discovery::well_known_route`]), over the same paths the
/// pool's own published locators are built from, so a document this service announces and
/// the route that serves it cannot drift. The pool id has to have the FORM this service
/// mints one in, which is what this service answers for, so a path of the same shape
/// addressed to another mounted service is not claimed here.
fn well_known_route(uri: &str) -> Option<(&str, WellKnownDocument)> {
    ::service_common::openid_discovery::well_known_route(uri, &|user_pool_id| {
        is_user_pool_id_shaped(user_pool_id)
    })
}

/// The pool and the level whose hosted UI logo image `uri` addresses, for a
/// request path of the form `/<UserPoolId>/<ClientId>/assets/login_logo.png`,
/// and `None` for every other path.
///
/// This is the path [`crate::state::hosted_logo_url`] builds — the two read the
/// same [`crate::state::HOSTED_LOGO_FILE`], so a locator this service hands out
/// and the route that serves it cannot drift. Both segments have to have the
/// FORM this service mints them in, so a path of the same shape addressed to
/// another mounted service (a path-style object GET, say) is not mistaken for a
/// locator this service published.
fn hosted_logo_route(uri: &str) -> Option<(&str, &str)> {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let (user_pool_id, tail) = path.strip_prefix('/')?.split_once('/')?;
    let (client_id, file) = tail.split_once('/')?;
    (file == crate::state::HOSTED_LOGO_FILE
        && is_user_pool_id_shaped(user_pool_id)
        && is_client_id_shaped(client_id))
    .then_some((user_pool_id, client_id))
}

/// The pool, the level and the CSS version whose hosted UI stylesheet `uri`
/// addresses, for a request path of the form
/// `/<UserPoolId>/<ClientId>/<CSSVersion>/assets/CSS/custom-css.css`, and `None`
/// for every other path.
///
/// This is the path [`crate::state::hosted_css_url`] builds — the two read the
/// same [`crate::state::HOSTED_CSS_FILE`], so a locator this service hands out
/// and the route that serves it cannot drift. Every segment has to have the FORM
/// this service mints it in, so a path of the same shape addressed to another
/// mounted service is not mistaken for a locator this service published.
fn hosted_css_route(uri: &str) -> Option<(&str, &str, &str)> {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    let (user_pool_id, tail) = path.strip_prefix('/')?.split_once('/')?;
    let (client_id, tail) = tail.split_once('/')?;
    let (css_version, file) = tail.split_once('/')?;
    (file == crate::state::HOSTED_CSS_FILE
        && is_user_pool_id_shaped(user_pool_id)
        && is_client_id_shaped(client_id)
        && crate::state::is_css_version_shaped(css_version))
    .then_some((user_pool_id, client_id, css_version))
}

/// Whether `candidate` has the form of a `UserPoolIdType`: the modelled pattern
/// `^[\w-]+_[0-9a-zA-Z]+$` and length 1..55 (this service's model). The suffix
/// carries no underscore, so the LAST one separates the two halves.
fn is_user_pool_id_shaped(candidate: &str) -> bool {
    let Some((prefix, suffix)) = candidate.rsplit_once('_') else {
        return false;
    };
    candidate.len() <= 55
        && !prefix.is_empty()
        && !suffix.is_empty()
        && prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Whether `candidate` has the form of a `ClientIdType`: the modelled pattern
/// `^[\w+]+$` and length 1..128 (this service's model), which the pool-level
/// default [`crate::state::ALL_APP_CLIENTS`] also satisfies.
fn is_client_id_shaped(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate.len() <= 128
        && candidate
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+'))
}

/// The media type a stored logo image is served as, read from the image's own
/// leading bytes by `infer`, the crate this workspace identifies a file's type
/// with ([`crate::state::detected_extension`] reads a branding asset's type
/// from the same place). A browser renders a login logo from the image formats
/// that announce themselves there; bytes that announce no IMAGE at all are
/// served as unnamed binary rather than as an image they are not.
fn logo_media_type(image: &[u8]) -> &'static str {
    ::infer::get(image)
        .filter(|kind| kind.matcher_type() == ::infer::MatcherType::Image)
        .map_or("application/octet-stream", |kind| kind.mime_type())
}

/// Whether the routing key the framework resolves for `parts` is `signing_name`.
///
/// This is `emulator_server::can_handle_based_on_route_key`'s rule applied over
/// `Parts`: that helper takes a whole buffered `http::Request`, which the
/// `Service::can_handle` seam does not receive. Comparison is case-insensitive on a
/// trimmed name, as there. It answers for every SIGNED request (the credential scope
/// carries the signing name) and for one addressed by this service's endpoint host.
fn routes_to_signing_name(parts: &http::request::Parts, signing_name: &str) -> bool {
    smithy_server_runtime::resolve_route_key(parts)
        .is_some_and(|key| key.eq_ignore_ascii_case(signing_name.trim()))
}

/// Whether `parts` carries NO SigV4 credential scope, names the service whose shape id
/// is `service_shape_id` in its `X-Amz-Target`, and arrives on the path this service's
/// protocol uses.
///
/// The three conjuncts, each for its own reason:
///
/// * NO credential scope — neither an `Authorization` header nor a presigned
///   `X-Amz-Credential` query parameter. The framework resolves a routing key from the
///   scope FIRST (`emulator_server::resolve_route_key`), so a request signed for another
///   service resolves to that service and must not be claimed here however it is
///   targeted; reading the target only in the scope's absence keeps the framework's
///   precedence instead of competing with it.
/// * the target NAMES this service — read with the framework's own
///   `service_from_target`, which takes the segment before the first dot and normalises
///   it the way a routing key is normalised. This service's published target prefix is a
///   single Smithy identifier (`AWSCognitoIdentityProviderService`), so that segment IS
///   the shape's local name; the comparison is therefore against the shape id the
///   generated identity states, with its namespace dropped, and nothing is written out
///   here that the model does not state.
/// * the ROOT path, which is the only path an `awsJson` operation posts to. A request
///   that names this service out of band while addressing some other model's REST path
///   contradicts itself, so it must reach NOBODY rather than a handler picked off the
///   target alone.
fn unsigned_target_names_shape(parts: &http::request::Parts, service_shape_id: &str) -> bool {
    if emulator_server::service_from_sigv4(&parts.headers).is_some()
        || emulator_server::service_from_sigv4_query(&parts.uri).is_some()
    {
        return false;
    }
    let shape_name = service_shape_id
        .split('#')
        .next_back()
        .unwrap_or(service_shape_id)
        .trim();
    emulator_server::service_from_target(&parts.headers)
        .is_some_and(|named| named.eq_ignore_ascii_case(shape_name))
        && parts.uri.path().trim_matches('/').is_empty()
}

#[cfg(test)]
mod tests {
    //! The two names this ONE `awsJson` endpoint answers on, over the signals a request
    //! can carry, beside the two non-modelled paths this endpoint serves a document and
    //! an image on. `tests/all/initiate_auth.rs` asserts the routing rule on the wire,
    //! through the router, `tests/all/token_signing.rs` fetches the key set over it and
    //! `tests/all/ui_customization.rs` fetches a stored logo over it; these tables are
    //! the rules themselves, row by row.
    //!
    //! One more thing a wire test cannot see lives here: that the hand-maintained
    //! `wrap_operations!` list is the WHOLE surface.

    use aws_smithy_schema_server::constraints;
    use super::{
        hosted_logo_route, logo_media_type, routes_to_signing_name, unsigned_target_names_shape,
        well_known_route, EmulatedService, ErasedServiceDefinition, WellKnownDocument,
    };
    use std::sync::Arc;

    /// This service's Smithy model, as it ships beside this crate. Read at test time
    /// rather than embedded: it is megabytes of JSON that no non-test build needs.
    const MODEL_PATH: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json"
    );

    /// The operation a rendering is read for where the rule under test is the member's own,
    /// whatever operation carried it: the members below are published by no operation of its
    /// own ([`super::published_constraints`]), so any name reads the member's rendering.
    const ANY_OPERATION: &str = "DescribeUserPool";

    /// RULE applied to the whole surface: every operation the model declares is served
    /// AUDITED and behind [`super::WithSubmittedValues`], under the same key the generated
    /// routing table is keyed by.
    ///
    /// The names come from the MODEL rather than from a second hand list, so an operation
    /// added to the model and not to the audited table fails here instead of silently
    /// going unrecorded and stating a summarised value in a refusal — and a key spelled
    /// differently from the generated table's fails here instead of silently never being
    /// reached by `override_operation`.
    #[test]
    fn every_modelled_operation_is_served_audited_with_its_submitted_values() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");
        let operations: Vec<&str> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "operation")
            .filter_map(|(id, _)| id.rsplit('#').next())
            .collect();
        assert!(
            operations.len() > 100,
            "case the model's surface: expected this service's operations, got {} of them",
            operations.len()
        );

        let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
        for operation in operations {
            assert!(
                service.entry.routing_table().get(operation).is_some(),
                "case {operation}: the generated table keys an operation by its shape name; \
                 this one resolved to nothing, so the wrapper's key spelling is wrong"
            );
            assert!(
                service.audited.get(operation).is_some(),
                "case {operation}: every modelled operation is served audited and behind \
                 WithSubmittedValues; this one is missing from the audited table, so a call \
                 to it is recorded nowhere and a constraint refusal of it states the \
                 framework's summary of a value instead of the value the caller submitted"
            );
        }
    }

    /// [`hosted_logo_route`] over the paths that reach this service: the locator
    /// this service publishes, and the paths that are not it — including one of
    /// the same SHAPE whose segments are not the form this service mints, which
    /// another mounted service may own.
    #[test]
    fn only_a_published_logo_locator_names_a_pool_and_a_level() {
        /// One row: a path that reaches this service, and the pool and level it
        /// addresses a logo of, if any.
        struct Row {
            case: &'static str,
            path: &'static str,
            expected: Option<(&'static str, &'static str)>,
        }

        let rows = [
            Row {
                case: "the pool-level default's logo",
                path: "/us-east-1_abc123def/ALL/assets/login_logo.png",
                expected: Some(("us-east-1_abc123def", "ALL")),
            },
            Row {
                case: "an app client's own logo",
                path: "/us-west-2_0a9b8c7d6/1h57kf5cpq17m0eml12eu8b4cg/assets/login_logo.png",
                expected: Some(("us-west-2_0a9b8c7d6", "1h57kf5cpq17m0eml12eu8b4cg")),
            },
            Row {
                case: "a logo with a cache-busting query",
                path: "/us-east-1_abc123def/ALL/assets/login_logo.png?v=2",
                expected: Some(("us-east-1_abc123def", "ALL")),
            },
            Row {
                case: "a path-style object of the same shape, whose first segment is no pool id",
                path: "/my-bucket/branding/assets/login_logo.png",
                expected: None,
            },
            Row {
                case: "a level whose id is outside ClientIdType's pattern",
                path: "/us-east-1_abc123def/not a client/assets/login_logo.png",
                expected: None,
            },
            Row {
                case: "another asset of the same level",
                path: "/us-east-1_abc123def/ALL/assets/background.png",
                expected: None,
            },
            Row {
                case: "the pool's key set, which is the other non-modelled route",
                path: "/us-east-1_abc123def/.well-known/jwks.json",
                expected: None,
            },
            Row {
                case: "the root path, where every modelled call goes",
                path: "/",
                expected: None,
            },
            Row {
                case: "a logo path with no leading slash",
                path: "us-east-1_abc123def/ALL/assets/login_logo.png",
                expected: None,
            },
        ];

        for row in rows {
            let actual = hosted_logo_route(row.path);
            assert_eq!(
                actual, row.expected,
                "case {:?} ({}): expected {:?}, got {actual:?}",
                row.case, row.path, row.expected
            );
        }
    }

    /// [`logo_media_type`] over the leading bytes each image format announces
    /// itself with, and over bytes that announce none.
    #[test]
    fn a_logo_is_served_as_the_format_its_own_bytes_announce() {
        // (case, leading bytes, expected media type)
        let rows: &[(&str, &[u8], &str)] = &[
            ("a PNG", b"\x89PNG\r\n\x1a\n rest", "image/png"),
            ("a JPEG", b"\xff\xd8\xff\xe0 rest", "image/jpeg"),
            ("a GIF87a", b"GIF87a rest", "image/gif"),
            ("a GIF89a", b"GIF89a rest", "image/gif"),
            ("a WebP", b"RIFF\x10\x00\x00\x00WEBPVP8 ", "image/webp"),
            (
                "a RIFF container that is not WebP",
                b"RIFF\x10\x00\x00\x00WAVEfmt ",
                "application/octet-stream",
            ),
            (
                "markup, which is never served as markup",
                b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
                "application/octet-stream",
            ),
            ("bytes too short to announce anything", b"\x89P", "application/octet-stream"),
        ];

        for (case, image, expected) in rows {
            let actual = logo_media_type(image);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// [`well_known_route`] over the paths that reach this service: each
    /// well-known document a pool publishes, and the paths that are neither.
    #[test]
    fn only_a_pools_well_known_document_paths_name_a_pool_and_a_document() {
        /// One row: a path that reaches this service, and the pool and the
        /// document it addresses, if any.
        struct Row {
            case: &'static str,
            path: &'static str,
            expected: Option<(&'static str, WellKnownDocument)>,
        }

        let rows = [
            Row {
                case: "a pool's key set",
                path: "/us-east-1_abc123def/.well-known/jwks.json",
                expected: Some(("us-east-1_abc123def", WellKnownDocument::KeySet)),
            },
            Row {
                case: "a pool's key set with a query string",
                path: "/us-west-2_0a9b8c7d6/.well-known/jwks.json?cachebust=1",
                expected: Some(("us-west-2_0a9b8c7d6", WellKnownDocument::KeySet)),
            },
            Row {
                case: "a pool's discovery document",
                path: "/us-east-1_abc123def/.well-known/openid-configuration",
                expected: Some((
                    "us-east-1_abc123def",
                    WellKnownDocument::OpenIdConfiguration,
                )),
            },
            Row {
                case: "a pool's discovery document with a query string",
                path: "/us-west-2_0a9b8c7d6/.well-known/openid-configuration?v=1",
                expected: Some((
                    "us-west-2_0a9b8c7d6",
                    WellKnownDocument::OpenIdConfiguration,
                )),
            },
            Row {
                case: "the root path, where every modelled call goes",
                path: "/",
                expected: None,
            },
            Row {
                case: "a well-known document no pool publishes",
                path: "/us-east-1_abc123def/.well-known/oauth-authorization-server",
                expected: None,
            },
            Row {
                case: "a key set with no pool id",
                path: "//.well-known/jwks.json",
                expected: None,
            },
            Row {
                case: "a first segment that is no pool id",
                path: "/my-bucket/.well-known/jwks.json",
                expected: None,
            },
            Row {
                case: "a deeper path under a pool",
                path: "/us-east-1_abc123def/oauth2/token",
                expected: None,
            },
            Row {
                case: "a path with no leading slash",
                path: "jwks.json",
                expected: None,
            },
        ];

        for row in rows {
            let actual = well_known_route(row.path);
            assert_eq!(
                actual, row.expected,
                "case {:?} ({}): expected {:?}, got {actual:?}",
                row.case, row.path, row.expected
            );
        }
    }

    /// This service's SigV4 signing name and Smithy shape id, as the generated identity
    /// states them (`smithy_query(query="service_info")`: `sigv4Name` `cognito-idp`,
    /// service shape `com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService`).
    const SIGNING_NAME: &str = "cognito-idp";
    const SHAPE_ID: &str = "com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService";

    /// A credential scope naming `signing_name`, the primary routing signal.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=abc"
        )
    }

    /// One row: how the request is addressed — its credential scope, its `X-Amz-Target`,
    /// its `Host` and its request URI, each absent as `None` — and whether this service
    /// claims it.
    struct Row {
        case: &'static str,
        scope: Option<&'static str>,
        target: Option<&'static str>,
        host: Option<&'static str>,
        uri: &'static str,
        expected: bool,
    }

    /// The path every `awsJson` operation posts to.
    const ROOT: &str = "/";

    #[test]
    fn this_endpoint_answers_on_its_signing_name_and_on_its_shape_name() {
        let rows = [
            Row {
                case: "signed for it, targeted at it",
                scope: Some(SIGNING_NAME),
                target: Some("AWSCognitoIdentityProviderService.AdminGetUser"),
                host: None,
                uri: ROOT,
                expected: true,
            },
            Row {
                // The unsigned sign-in call this rule exists for: no credential scope,
                // so the target is all that names the service.
                case: "unsigned, targeted at it",
                scope: None,
                target: Some("AWSCognitoIdentityProviderService.InitiateAuth"),
                host: None,
                uri: ROOT,
                expected: true,
            },
            Row {
                case: "unsigned, targeted at it, on the emulator's own host",
                scope: None,
                target: Some("AWSCognitoIdentityProviderService.InitiateAuth"),
                host: Some("127.0.0.1:9297"),
                uri: ROOT,
                expected: true,
            },
            Row {
                // The target tier outranks the `Host` tier in the framework's own
                // resolver, so the peer that host names resolves the same
                // target-derived key and does not claim this request either.
                case: "unsigned, targeted at it, on another service's endpoint host",
                scope: None,
                target: Some("AWSCognitoIdentityProviderService.InitiateAuth"),
                host: Some("lambda.us-east-1.amazonaws.com"),
                uri: ROOT,
                expected: true,
            },
            Row {
                case: "unsigned, lower-cased target prefix",
                scope: None,
                target: Some("awscognitoidentityproviderservice.InitiateAuth"),
                host: None,
                uri: ROOT,
                expected: true,
            },
            Row {
                case: "unsigned, targeted at the separate Cognito Identity service",
                scope: None,
                target: Some("AWSCognitoIdentityService.GetId"),
                host: None,
                uri: ROOT,
                expected: false,
            },
            Row {
                // The credential scope outranks the target, so a request signed for
                // another service does not reach this one.
                case: "signed for another service, targeted at it",
                scope: Some("lambda"),
                target: Some("AWSCognitoIdentityProviderService.InitiateAuth"),
                host: None,
                uri: ROOT,
                expected: false,
            },
            Row {
                // A request that names this service out of band while addressing
                // another model's REST path contradicts itself: it reaches nobody.
                case: "unsigned, targeted at it, on a REST path",
                scope: None,
                target: Some("AWSCognitoIdentityProviderService.InitiateAuth"),
                host: None,
                uri: "/identitypools/pool-1",
                expected: false,
            },
            Row {
                case: "unsigned, addressed by its endpoint host",
                scope: None,
                target: None,
                host: Some("cognito-idp.us-east-1.amazonaws.com"),
                uri: ROOT,
                expected: true,
            },
            Row {
                case: "no routing signal at all",
                scope: None,
                target: None,
                host: None,
                uri: ROOT,
                expected: false,
            },
        ];

        for row in rows {
            let mut builder = super::http::Request::builder()
                .method("POST")
                .uri(row.uri);
            if let Some(scope) = row.scope {
                builder = builder.header("authorization", authorization(scope));
            }
            if let Some(target) = row.target {
                builder = builder.header("x-amz-target", target);
            }
            if let Some(host) = row.host {
                builder = builder.header("host", host);
            }
            let parts = builder
                .body(())
                .expect("a well-formed test request")
                .into_parts()
                .0;
            let actual = routes_to_signing_name(&parts, SIGNING_NAME)
                || unsigned_target_names_shape(&parts, SHAPE_ID);
            assert_eq!(
                actual, row.expected,
                "case {:?}: expected this service to claim it == {}, got {actual}",
                row.case, row.expected
            );
        }
    }

    /// RULE: every member name [`super::PATTERN_QUOTED_AS_WRITTEN`] holds is a member THIS
    /// MODEL declares, at a position that carries a `@pattern` whose text is anchored at
    /// both ends — so the set cannot name a member the model does not have, or one whose
    /// expression the rendering would not change.
    ///
    /// Read off the model rather than restated, so a member renamed or a pattern rewritten
    /// in the model fails here instead of leaving a stale name behind in the set.
    #[test]
    fn every_member_quoted_as_written_is_a_patterned_member_of_this_model() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");

        /// The `@pattern` the shape `target` declares, if any — and, for a COLLECTION, the one
        /// its ELEMENT or VALUE shape declares, which is the expression a clause nested at
        /// that collection member states ([`super::collection_constraints`]). A member whose
        /// target is a prelude shape this model does not declare has none.
        fn declared_pattern<'m>(
            shapes: &'m serde_json::Map<String, serde_json::Value>,
            target: &str,
        ) -> Option<&'m str> {
            let shape = shapes.get(target)?;
            if let Some(pattern) = shape
                .get("traits")
                .and_then(|traits| traits.get("smithy.api#pattern"))
                .and_then(serde_json::Value::as_str)
            {
                return Some(pattern);
            }
            let entry = shape
                .get("member")
                .or_else(|| shape.get("value"))?
                .get("target")?
                .as_str()?;
            declared_pattern(shapes, entry)
        }

        for member in super::PATTERN_QUOTED_AS_WRITTEN {
            // Every structure member of the model whose lowerCamel name is this one, with
            // the pattern its target declares.
            let patterns: Vec<&str> = shapes
                .values()
                .filter(|shape| shape["type"] == "structure")
                .filter_map(|shape| shape["members"].as_object())
                .flat_map(|members| members.iter())
                .filter(|(name, _)| constraints::path::member(name) == *member)
                .filter_map(|(_, declaration)| {
                    declared_pattern(shapes, declaration["target"].as_str()?)
                })
                .collect();
            assert!(
                !patterns.is_empty(),
                "case {member:?}: the set names a member this model declares with a declared \
                 @pattern; the model has no such patterned member"
            );
            for pattern in patterns {
                assert!(
                    pattern.starts_with('^') && pattern.ends_with('$'),
                    "case {member:?}: its modelled expression is anchored at both ends, so \
                     quoting it as written is what distinguishes this member; got {pattern:?}"
                );
                assert_eq!(
                    super::pattern_as_stated(ANY_OPERATION, member, pattern),
                    pattern,
                    "case {member:?}: its clause quotes the modelled expression as written, got \
                     {:?}",
                    super::pattern_as_stated(ANY_OPERATION, member, pattern)
                );
                assert_eq!(
                    super::pattern_as_stated(ANY_OPERATION, "userPoolId", pattern),
                    super::unanchored(pattern),
                    "case {member:?}: the same expression on a member outside the set loses the \
                     whole-value pair, got {:?}",
                    super::pattern_as_stated(ANY_OPERATION, "userPoolId", pattern)
                );
            }
        }
    }

    /// RULE: the member the null-check sentence names
    /// ([`super::absent_user_pool_id_sentence`]) is a member THIS MODEL declares, spelled as
    /// the model spells it, and the path the sentence keys on is the validation path the
    /// framework spells that same member as.
    ///
    /// Read off the model rather than restated, so the member renamed in the model fails here
    /// instead of leaving a sentence naming a member no request can carry.
    #[test]
    fn the_pool_id_the_null_check_names_is_this_models_member() {
        let model = std::fs::read_to_string(MODEL_PATH)
            .expect("the model that generated this crate ships beside it");
        let model: serde_json::Value =
            serde_json::from_str(&model).expect("the model that generated this crate is JSON");
        let shapes = model["shapes"]
            .as_object()
            .expect("a Smithy model declares shapes");

        // Every operation input of this model that REQUIRES the member the sentence names.
        let requiring: Vec<&String> = shapes
            .iter()
            .filter(|(_, shape)| shape["type"] == "structure")
            .filter(|(_, shape)| {
                shape["members"][super::USER_POOL_ID_MEMBER]["traits"]
                    .get("smithy.api#required")
                    .is_some()
            })
            .map(|(name, _)| name)
            .collect();
        assert!(
            !requiring.is_empty(),
            "the sentence names {:?}, which this model declares as a required member of no \
             request at all",
            super::USER_POOL_ID_MEMBER
        );
        assert_eq!(
            constraints::path::member(super::USER_POOL_ID_MEMBER),
            super::USER_POOL_ID_MEMBER_PATH,
            "the path the sentence keys on must be the one the framework spells {:?} as, got {:?}",
            super::USER_POOL_ID_MEMBER,
            constraints::path::member(super::USER_POOL_ID_MEMBER)
        );
    }
}
