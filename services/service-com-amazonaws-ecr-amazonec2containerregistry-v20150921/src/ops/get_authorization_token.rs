// SPDX-License-Identifier: CC0-1.0

//! @op GetAuthorizationToken
//!
//! ## What this operation does here
//!
//! It MINTS a `docker login` credential for the private registry this emulator serves.
//! The model documents the operation as "Retrieves an authorization token. An
//! authorization token represents your IAM authentication credentials", so the call
//! itself is what produces the credential; there is no stored token for it to report.
//! The token is the base64 of `user:password`
//! (`AuthorizationData$authorizationToken`: "When the string is decoded, it is presented
//! in the format `user:password` for private registry authentication using `docker
//! login`"), it expires [`AUTHORIZATION_TOKEN_LIFETIME`] after this call, and it is
//! reported beside the registry URL a `docker login` points at.
//!
//! That URL is the registry a `docker login` authenticates against and every pull after it
//! goes to, so it names THE REGISTRY the token was issued for, in the spelling that registry is
//! PUBLISHED under: the ADDRESS this emulator answers that registry's registry API at — the
//! `host:port` of the socket the core opened for it, or the endpoint the caller reached this
//! emulator on where that registry was given no socket of its own — behind a scheme
//! (`crate::state::registry_login_url` over `crate::state::published_registry_authority`, the
//! very authority a repository of that registry is published at). It is therefore the SAME
//! registry authority `Repository$repositoryUri` carries ahead of the repository's own name, so
//! a client that logs in at this URL and then pushes or pulls what `DescribeRepositories`
//! reported is talking to one registry — and it is DIALLED as it stands: the holder of the
//! value resolves its host through its OWN resolver, which answers the names a zone reserves
//! and not labels somebody prefixed to them, so a name composed by writing the registry's
//! documented labels over a zone is reachable by the readers of this process alone and never by
//! a `docker login` off it. That name is SERVED BESIDE the published address for a client
//! pointed at it by hand (`crate::state::published_registry_name`,
//! `crate::state::registry_address`); `crate::service`'s registry data plane is what answers
//! there, for either spelling.
//! WHICH registry the token speaks for is recorded with the issue, and a pull
//! presenting it addresses that registry (`crate::state::registry_v2`).
//!
//! `registryIds` decides HOW MANY objects are reported, and nothing about WHAT each one
//! authorizes. The output member is documented as "A list of authorization token data
//! objects that correspond to the registryIds values in the request"
//! (`GetAuthorizationTokenResponse$authorizationData`), so the answer corresponds to the
//! request list ENTRY BY ENTRY: a request naming N registry ids is answered with N objects
//! in request order, and a request naming none with exactly one, for the default registry
//! ("If you do not specify a registry, the default registry is assumed",
//! `GetAuthorizationTokenRequest$registryIds`). What an entry's VALUE is changes nothing
//! about the credential issued for it, because the member is `@deprecated` with the reason
//! spelled out — "This field is deprecated. The returned authorization token can be used to
//! access any Amazon ECR registry that the IAM principal has access to, specifying a
//! registry ID doesn't change the permissions scope of the authorization token." — so every
//! object reports a credential for the registry the CALLER's own principal reaches, at the
//! one registry URL this emulator answers that caller at, whichever ids were named.
//! The member's modelled `@length(1..10)` and the 12-digit shape of its entries are
//! still refused centrally, before this handler runs.
//!
//! What is written to the store is the ISSUE, never the secret: the password is minted by
//! the emulator's credential store (never constructed here), removed from that store again
//! so the emulator does not go on accepting it as SigV4, and this registry records only
//! the content DIGEST of it with the window it was issued for and the principal it was
//! issued to (`crate::state::registry_v2`). That record is what lets this registry's
//! Docker Registry v2 data plane (`crate::service`) recognise the credential a `docker
//! pull` presents as one of its own: a token nothing recorded would reach no repository,
//! and the password itself is held nowhere.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetAuthorizationToken::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetAuthorizationToken`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! Retrieves an authorization token. An authorization token represents your IAM
//! authentication credentials and can be used to access any Amazon ECR registry that your
//! IAM principal has access to. The authorization token is valid for 12 hours. The
//! authorizationToken returned is a base64 encoded string that can be decoded and used in a
//! docker login command to authenticate to a registry. The CLI offers an get-login-password
//! command that simplifies the login process. For more information, see Registry
//! authentication in the Amazon Elastic Container Registry User Guide.
//!
//! ## Input
//!
//! * `registryIds` (GetAuthorizationTokenRegistryIdList, len 1..10) — A list of Amazon Web
//!   Services account IDs that are associated with the registries for which to get
//!   AuthorizationData objects. If you do not specify a registry, the default registry is
//!   assumed.
//!
//! ## Output
//!
//! * `authorizationData` (AuthorizationDataList) — A list of authorization token data objects
//!   that correspond to the registryIds values in the request. The size of the authorization
//!   token returned by Amazon ECR is not fixed. We recommend that you don't make assumptions
//!   about the maximum size.
//!
//! ## Errors
//!
//! * `InvalidParameterException` (HTTP 400) — The specified parameter is invalid. Review the
//!   available parameters for the API request.
//! * `ServerException` (HTTP 500) — These errors are usually caused by a server-side issue.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetAuthorizationTokenError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetAuthorizationTokenError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.ecr#GetAuthorizationToken")]
#[derive(Debug)]
pub enum GetAuthorizationTokenErrorModeled {
    InvalidParameterException(InvalidParameterException),
    ServerException(ServerException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_authorization_token::GetAuthorizationTokenError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetAuthorizationTokenError = crate::scaffolded::Scaffolded<GetAuthorizationTokenErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetAuthorizationTokenErrorModeled> for GetAuthorizationTokenError {
    fn from(modeled: GetAuthorizationTokenErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetAuthorizationToken` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetAuthorizationToken<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetAuthorizationToken<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetAuthorizationToken<Eng>
{
    type Input = GetAuthorizationTokenInput;
    type Output = GetAuthorizationTokenOutput;
    type Error = GetAuthorizationTokenError;

    const NAME: &'static str = "GetAuthorizationToken";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_AUTHORIZATION_TOKEN_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_AUTHORIZATION_TOKEN_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // How many authorization data objects this call is for: the response
        // "correspond[s] to the registryIds values in the request" entry by entry, and a
        // request naming no registry assumes the default one, which is exactly one object.
        // The VALUES are `@deprecated` and change nothing about what is issued for an
        // entry; see the module docs.
        let requested = requested_authorization_data(input.registry_ids.as_deref());

        // The token authorizes `docker login` against the registry this store holds, so
        // an unreachable store means there is no registry to authorize access to. The
        // router builds the one engine that carries the store, so this is unreachable
        // there.
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(server_error());
        };

        // Who is asking, and whether anything in force lets it. `GetAuthorizationToken`
        // addresses no repository — "A client can use the returned token to access any
        // Amazon ECR registry that the IAM principal has access to" — so it is decided on
        // the wildcard an IAM statement names a registry-level action on, and on the
        // identity-based documents alone: there is no repository here whose own policy
        // could share one (`crate::state::authorization`). It is the same question the
        // in-process pull gate asks before an agent fetches a manifest, asked here of the
        // principal that signed this call, and it is taken BEFORE any credential is minted
        // — a refused caller is issued nothing.
        if let Some(denied) =
            crate::state::authorization::denied_on_registry(&*self.engine, ctx, Self::NAME)
        {
            return Err(denied);
        }

        // The principal every credential this call issues speaks for, recorded with each
        // issue so a pull made with it is decided — and its pull time withheld — for exactly
        // that principal: the session AWS reports for this call, and the IAM entity whose
        // documents and exclusions are in force on it.
        let caller = crate::state::authorization::caller(&*self.engine, ctx);
        let principal_arn = caller.arn.clone();
        let entity_arn = caller.entity_arn.unwrap_or_else(|| caller.arn.clone());
        // The tokens are for the registry of the Region the call was made against: an Amazon
        // ECR registry is one account's in one Region, so a pull presenting one of these
        // credentials addresses that Region's registry.
        let region = crate::state::request_region(ctx.parts());
        // The registry URL a `docker login` is pointed at: the authority this emulator
        // PUBLISHES that registry's repositories at — the `host:port` of the socket it answers
        // that registry's registry API on — behind a scheme. One registry URL for every object
        // reported, because every object authorizes the same caller against the registry it
        // reaches: an entry's `registryIds` value is `@deprecated` and moves no permissions
        // scope. The authority is resolved before the store guard below is taken, because
        // publishing a registry opens a socket and no lock is held across an await.
        let registry_authority = crate::state::published_registry_authority(
            &*self.engine,
            &state,
            ctx,
            &region,
        )
        .await;
        let proxy_endpoint = crate::state::registry_login_url(&registry_authority);

        // Every password this call needs, minted BEFORE any of them is recorded: a call
        // that cannot mint one of the credentials it was asked for is answered with the
        // modelled server fault, and then this registry must honour none of them — a
        // credential recorded for a caller that was handed nothing would authorize a pull
        // nobody can make and nobody asked for.
        let mut minted = Vec::with_capacity(requested);
        for _ in 0..requested {
            let Some(password) = mint_registry_password(ctx.credential_store()) else {
                // The credential store minted no secret, and this operation will not invent
                // one: a token nothing generated is not a credential.
                return Err(server_error());
            };
            minted.push(password);
        }

        let issued_at = ::std::time::SystemTime::now();
        let expires_at = issued_at + AUTHORIZATION_TOKEN_LIFETIME;
        // The ISSUES are recorded — never the passwords (see the module docs and
        // `crate::state::registry_v2`) — because this registry's data plane has to recognise
        // the credential when the pull arrives: a `docker pull` presents this very pair as
        // Basic authorization, and a credential nothing recorded would reach no repository.
        // Every object a call reports is a credential of its own, so each is recorded on its
        // own and a client that zips the answer against the registry ids it sent holds a
        // credential this registry honours for each of them.
        {
            let mut store = state.lock();
            for password in &minted {
                store.record_registry_credential(
                    password,
                    &region,
                    issued_at,
                    expires_at,
                    &principal_arn,
                    &entity_arn,
                );
                // Issuing a registry credential is the security-relevant event of this
                // operation, so each issue is attributable in the emulator's log: which
                // operation, the access key id the request presented, the endpoint and
                // expiry of what was issued, and the outcome. Neither the token nor the
                // password is logged — only the caller gets those.
                ::tracing::info!(
                    operation = Self::NAME,
                    presented_access_key_id = %::engine::extract_akid(&ctx.parts().headers),
                    proxy_endpoint = %proxy_endpoint,
                    expires_at_unix_seconds = expires_at
                        .duration_since(::std::time::SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                    outcome = "issued",
                    "issued a private registry authorization token"
                );
            }
        }

        Ok(GetAuthorizationTokenOutput {
            // One object per registry id the request named, in request order, and one for
            // the default registry when it named none; see the module docs.
            authorization_data: Some(
                minted
                    .iter()
                    .map(|password| authorization_data(password, expires_at, &proxy_endpoint))
                    .collect(),
            ),
        })
    }
}

/// How many `authorizationData` objects a call naming `registry_ids` is answered with: one
/// per entry of the list, and exactly one when the request names no registry at all.
///
/// `GetAuthorizationTokenResponse$authorizationData` is "A list of authorization token data
/// objects that correspond to the registryIds values in the request", so the answer
/// corresponds to the request list entry by entry, and
/// `GetAuthorizationTokenRequest$registryIds` states the case of a request naming none —
/// "If you do not specify a registry, the default registry is assumed". A list with no
/// entries is refused centrally against the member's modelled `@length(min: 1)` before this
/// handler runs; were one to arrive it names no registry either, so it is the default
/// registry's one object as well — never an empty answer.
///
/// The count is CLAMPED to [`MAX_AUTHORIZATION_DATA`] here as well: how many credentials one
/// call mints is driven by a list a caller chooses the length of, so the ceiling the member's
/// own `@length` states is applied where the minting happens and not only in the walk that
/// refuses a longer list.
fn requested_authorization_data(registry_ids: Option<&[String]>) -> usize {
    registry_ids.map_or(1, |ids| ids.len().clamp(1, MAX_AUTHORIZATION_DATA))
}

/// The most `authorizationData` objects one call is answered with, which is the most
/// registry ids one may name: `GetAuthorizationTokenRegistryIdList` is modelled
/// `@length(min: 1, max: 10)`
/// (`smithy_query(query="shape",shape="GetAuthorizationTokenRegistryIdList")`), so a request
/// past it is refused rather than answered and no call mints more credentials than this.
const MAX_AUTHORIZATION_DATA: usize = 10;

/// ONE `docker login` credential as the registry reports it: the `AuthorizationData` for
/// the password `password`, issued until `expires_at` and reported beside
/// `proxy_endpoint`.
///
/// The token is the base64 of `user:password`
/// (`AuthorizationData$authorizationToken`). The codec is `aws_smithy_types::base64`, the
/// standard-alphabet encoder the wire serializer already uses for every Smithy blob, so the
/// token carries the same alphabet a client's base64 decoder expects.
fn authorization_data(
    password: &str,
    expires_at: ::std::time::SystemTime,
    proxy_endpoint: &str,
) -> AuthorizationData {
    let token = ::aws_smithy_types::base64::encode(format!("{AUTHORIZATION_TOKEN_USER}:{password}"));
    AuthorizationData {
        authorization_token: Some(token),
        expires_at: Some(crate::state::reported_instant(expires_at)),
        proxy_endpoint: Some(proxy_endpoint.to_string()),
    }
}

/// The user half of the `user:password` pair an ECR authorization token decodes to.
///
/// `AuthorizationData$authorizationToken` documents the decoded form as `user:password`
/// "for private registry authentication using `docker login`", and ECR publishes that
/// user as the literal `AWS`: the documented login is
/// `docker login --username AWS --password <token> <proxyEndpoint>`.
pub const AUTHORIZATION_TOKEN_USER: &str = "AWS";

/// How long an authorization token this registry issues stays valid.
///
/// `AuthorizationData$expiresAt` states the duration itself — "The Unix time in seconds
/// and milliseconds when the authorization token expires. Authorization tokens are valid
/// for 12 hours." — so this is a duration the service documents, not a chosen one.
pub const AUTHORIZATION_TOKEN_LIFETIME: ::std::time::Duration =
    ::std::time::Duration::from_secs(12 * 60 * 60);

/// A fresh registry password for this token's `user:password` pair.
///
/// It is minted by the emulator's credential store, the one component that generates
/// secrets, and then removed from that store again: the password authenticates
/// `docker login` to a container registry, NOT a SigV4 request to this emulator, so the
/// emulator must not go on accepting it as one, and nothing accumulates per call.
///
/// `None` when the store minted no session-token secret, or when the minted credential
/// could not be removed from the store again — a password the emulator would still
/// accept as SigV4 is not the credential this operation promises, so it is refused
/// rather than handed out, and the failed removal is logged.
fn mint_registry_password(store: &::emulator_server::CredentialStore) -> Option<String> {
    let minted = store.create(&::emulator_server::aws_credentials::AWS_SESSION);
    let password = minted
        .secret(::emulator_server::aws_credentials::SESSION_TOKEN)
        .map(str::to_string);
    // The password is not a credential of this emulator; see above.
    if let Err(error) = store.delete(&minted.id) {
        ::tracing::warn!(
            operation = "GetAuthorizationToken",
            access_key_id = %minted.id,
            error = ?error,
            "a credential minted for an authorization token could not be deleted"
        );
        return None;
    }
    password
}

/// The modelled server fault for a token this emulator could not produce.
fn server_error() -> GetAuthorizationTokenError {
    GetAuthorizationTokenErrorModeled::ServerException(ServerException {
        message: Some("The ECR emulator could not issue an authorization token.".to_string()),
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many objects a call is answered with, over the whole class of `registryIds`
    /// values: the member absent, each count the modelled `@length(min: 1, max: 10)` admits
    /// — both bounds included — and the counts on either side of those bounds, which the
    /// walk refuses before this handler runs and which are clamped here regardless.
    #[test]
    fn the_count_reported_is_the_count_requested() {
        let ids: Vec<String> = (0..12)
            .map(|n| format!("{:012}", 900_000_000_000u64 + n))
            .collect();

        // (case, the registryIds the request carried, the objects it is answered with)
        let mut rows: Vec<(String, Option<&[String]>, usize)> = vec![
            (
                "no registryIds: the default registry".to_string(),
                None,
                1,
            ),
            (
                "the empty list, one below the modelled minimum".to_string(),
                Some(&ids[..0]),
                1,
            ),
        ];
        for count in 1..=MAX_AUTHORIZATION_DATA {
            rows.push((format!("{count} registry ids"), Some(&ids[..count]), count));
        }
        for past in [MAX_AUTHORIZATION_DATA + 1, ids.len()] {
            rows.push((
                format!("{past} registry ids, past the modelled maximum"),
                Some(&ids[..past]),
                MAX_AUTHORIZATION_DATA,
            ));
        }

        for (case, registry_ids, expected) in rows {
            let reported = requested_authorization_data(registry_ids);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected} authorizationData objects, got {reported}"
            );
        }
    }
}
