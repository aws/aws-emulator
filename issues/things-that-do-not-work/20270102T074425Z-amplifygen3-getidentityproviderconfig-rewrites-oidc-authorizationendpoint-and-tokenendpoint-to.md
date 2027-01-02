Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-environment-access-control-disable-and-list
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-environment-access-control-disable-and-list amplifygen3-oidc-identity-provider-put-and-delete
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetIdentityProviderConfig|2xx->2xx|$.IdentityProviderConfig.Oidc.AuthorizationEndpoint
Issue-Key: amplifygen3|GetIdentityProviderConfig|2xx->2xx|$.IdentityProviderConfig.Oidc.TokenEndpoint
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: e4da41f0ebf4e80957a3afaa73578519fb119f58

# amplifygen3 GetIdentityProviderConfig rewrites OIDC AuthorizationEndpoint and TokenEndpoint to the emulator's own listener address

> _Note: this issue was identified against the code base at commit `e4da41f0ebf4e80957a3afaa73578519fb119f58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdentityProviderConfig

## Description
Cause 1 of 1: GetIdentityProviderConfig reports the OIDC arm's AuthorizationEndpoint and TokenEndpoint with the provider's authority replaced by whatever address the emulator process answers on, instead of the endpoints the configuration actually holds.

AWS: GetIdentityProviderConfig (GET /apps/{AppName}/identity-provider-config, 200) returns IdentityProviderConfig, a union whose Oidc arm is OidcConfigOutput. Smithy: OidcConfigOutput.AuthorizationEndpoint / .TokenEndpoint are plain String members documented as "The authorization endpoint of the OpenID Connect (OIDC) provider" and "The token endpoint of the OpenID Connect (OIDC) provider" — i.e. the PROVIDER's endpoints. They are written by PutIdentityProviderConfig through OidcConfig.AuthorizationEndpoint / .TokenEndpoint (optional, pattern ^https://.*$); an endpoint the request omits comes from the configured IssuerUrl's provider metadata. Nothing in the model lets the service substitute an authority of its own: the read is a faithful report of the configured/resolved provider endpoints, so the host, port, path, query and fragment a caller gets back are the authorization server's own. The recorded responses show exactly that — each endpoint keeps the provider authority the configuration was established with, with only the provider's path (`/oauth2/authorize`, `/oauth2/token`) appended. The endpoint values are part of the resource's state, not of the deployment: two apps configured against two different providers must report two different authorities, and the reported authority must be the one a token of that provider is issued by.

Emulator: the read re-roots BOTH locators at the address this process announces, discarding the configured authority and keeping only path/query/fragment. On the replayed steps the recorded Oidc.AuthorizationEndpoint and Oidc.TokenEndpoint (provider authority + `/oauth2/authorize` and `/oauth2/token`) come back as `https://<emulator-host>:<emulator-port>/oauth2/authorize` and `https://<emulator-host>:<emulator-port>/oauth2/token` — the replay reported the two members as `resource_not_identified`, because the returned locators carry no provider identity at all. The status is 200 on both sides and every other member of the union matches, so this is purely the two endpoint values. Note the store is correct: PutIdentityProviderConfig persists the stated/discovered endpoints verbatim; the substitution happens only on the read path.

Why: a client that reads this configuration to learn which authorization server an app signs users in through is handed a locator that names the emulator rather than the provider. It cannot tell one app's provider from another's (every app's endpoints collapse to the same host:port), cannot compare the reported endpoint with the provider metadata published under the reported IssuerUrl (which the same response still returns unmodified, so the response is internally inconsistent), and cannot round-trip the value back into PutIdentityProviderConfig to reproduce the same configuration. Any assertion or bootstrap keyed on the provider's authority fails even though the configuration was written successfully.

Fix: the read projection for the OIDC arm — `StoredOidcConfig::reported` in services/service-com-amazonaws-amplifygen3-omega/src/state/identity_provider.rs, which passes both stored endpoints through `reported_endpoint(...)`/`announced_endpoint_base(...)`. The reported AuthorizationEndpoint and TokenEndpoint must be the stored values as resolved (the same values PutIdentityProviderConfig wrote), so that the provider's authority survives the read exactly as IssuerUrl already does in the member beside them.

This is not covered by the one open amplifygen3 wire issue, 20261224T114518Z-amplifygen3-listtagsforresource-tagging-surface-diverges-stale-create-time.md, which owns the ListTagsForResource tag-map and 404-message divergences only.

Traces: amplifygen3-environment-access-control-disable-and-list#task#8 (representative) and amplifygen3-oidc-identity-provider-put-and-delete#task#10 — same cluster, 2 affected steps.

## Evidence
Replay cluster divergence_key=service=amplifygen3|GetIdentityProviderConfig|status=200->200|keys=$.IdentityProviderConfig.Oidc.AuthorizationEndpoint,$.IdentityProviderConfig.Oidc.TokenEndpoint (verdict=mismatch, affected_count=2, stub_path empty, owned_by empty).

Expected (recorded AWS, 200): the provider's own endpoints, e.g.
  $.IdentityProviderConfig.Oidc.AuthorizationEndpoint = 'https://<provider-authority>/oauth2/authorize'
  $.IdentityProviderConfig.Oidc.TokenEndpoint        = 'https://<provider-authority>/oauth2/token'
where <provider-authority> is the authority of the endpoint/issuer the configuration was written with (in the recording, the app's hosted provider domain) — the fixed parts are the scheme and the provider's paths '/oauth2/authorize' and '/oauth2/token'; the authority is a value taken from the request/state, not a constant.

Actual (emulator, 200): both authorities replaced by the emulator's own listener authority, e.g. 'https://127.0.0.1:40709/oauth2/authorize' and 'https://127.0.0.1:40709/oauth2/token' (the host:port is per-run; the defect is that the configured authority is dropped at all, for every app, so the locator no longer identifies the provider). Replay classified both members 'resource_not_identified'. Status, error code and every other member of IdentityProviderConfig.Oidc match.

Code path: services/service-com-amazonaws-amplifygen3-omega/src/state/identity_provider.rs — `StoredOidcConfig::reported` sets authorization_endpoint/token_endpoint from `reported_endpoint(...)`, which splits the stored value at '://' and re-formats it as `{announced_base}{path-query-fragment}`; `announced_endpoint_base` supplies that base from the served/announced emulator authority. services/service-com-amazonaws-amplifygen3-omega/src/ops/put_identity_provider_config.rs stores the resolved endpoints unaltered via `crate::state::stored_oidc_config`, so the stored state is right and only the read diverges.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture amplifygen3-environment-access-control-disable-and-list and observe step task#8 (GetIdentityProviderConfig); likewise amplifygen3-oidc-identity-provider-put-and-delete step task#10.
3. Equivalently by hand: PutIdentityProviderConfig on an existing app with IdentityProviderConfig.Oidc naming IssuerUrl/ClientId/ClientSecret plus AuthorizationEndpoint='https://<some-provider-host>/oauth2/authorize' and TokenEndpoint='https://<some-provider-host>/oauth2/token'; then GET /apps/{AppName}/identity-provider-config.
4. The 200 response returns IdentityProviderConfig.Oidc.AuthorizationEndpoint/TokenEndpoint with '<some-provider-host>' replaced by the emulator's own host:port, while IssuerUrl beside them is returned unchanged. AWS returns the configured provider endpoints verbatim.
