Issue-Source: trace-sweep-divergence
Issue-Trace: sso-oidc-register-public-client-basic
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sso-oidc-register-public-client-basic
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: oidc|RegisterClient|2xx->2xx|$.clientSecret
Issue-Commit: 10f9501bd1a0eddcb3b514d27f32b2fd91173104

# RegisterClient mints clientSecret with the JWS protected header appended instead of leading the value

> _Note: this issue was identified against the code base at commit `10f9501bd1a0eddcb3b514d27f32b2fd91173104`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterClient

## Description
Cause 1 of 1: the `clientSecret` RegisterClient hands back is assembled in the wrong ORDER, so the value does not have the shape IAM Identity Center OIDC vends a registration secret in.

AWS: recorded behavior only — the Smithy model constrains `ClientSecret` only as `string` + `@sensitive` (smithy_query shape=ClientSecret: com.amazonaws.ssooidc#ClientSecret, no length/pattern), and `RegisterClient` is POST /client/register -> 200 with output members clientId/clientSecret/clientIdIssuedAt/clientSecretExpiresAt/authorizationEndpoint/tokenEndpoint. What the recording and the real service's secrets show is the FORM: a registration secret is a single base64url string that BEGINS with the base64url of its compact-JWS protected header (RFC 7515 §4) — the segment that decodes to {"kid":"key-<epoch-second>","alg":"HS384"} — and carries the authenticated material BEHIND it. The leading header segment is the one part of the value a reader can decode without the key; the nonce/authenticator bytes and the epoch second inside the kid are per-run values that fill the template, not part of it.

Emulator: it emits the two pieces in the opposite order — the base64url of (nonce || HMAC-SHA384 authenticator) first and the base64url of the protected header LAST. The replayed step returned 200 with $.clientSecret = 'ZNzXedOdF8giyKPlB_61IUd7XXwcYNKOYbCBabjzABQgM4PB99w__17SnhWXJhDTj7ggcn1oV8r7SJ-Jf8MpfQ' followed by the tail segment 'eyJraWQiOiJrZXktMTc5Njc2MzEyNyIsImFsZyI6IkhTMzg0In0', i.e. the base64url of {"kid":"key-<epoch>","alg":"HS384"} sitting at the END of the string where the recorded form carries it at the START. The fixture's templated secret (`{{client_secret_basic}}`) therefore fails to match: the divergence is in the value's structure, not in the random bytes or the epoch second it embeds.

Why: a client that persists and later re-reads an Identity Center registration (the SSO credential cache, any tool that inspects a cached clientSecret, or a token endpoint that resolves the key a presented secret was authenticated under) reads the LEADING base64url segment as the protected header. Against the emulator that segment decodes to random nonce/MAC bytes and not to a JSON object, so key resolution and any shape check on the secret fail, while the real service's secret parses. Nothing in the response distinguishes the two, so the client only fails later, when it spends the registration.

Fix: the client-secret minter in this service's state — `ClientSecretKey::draw_secret` in services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs must emit the protected header segment first and the nonce+authenticator material after it, and its reader `client_secret_protected_header` (which currently slices the TAIL at base64url_length(nonce+authenticator)) must be moved to read the leading segment so minter and reader stay in agreement. The RegisterClient handler itself is fine: it just publishes what `mint_client_credentials` returns.

Traces: sso-oidc-register-public-client-basic#task#1 (RegisterClient, 200 -> 200, $.clientSecret value_mismatch).

## Evidence
Fixture sso-oidc-register-public-client-basic, step task#1, operation RegisterClient.
Expected (recorded): HTTP 200, $.clientSecret matching the recorded registration-secret form — base64url value LEADING with the base64url of its protected header {"kid":"key-<epoch-second>","alg":"HS384"} (fixture template {{client_secret_basic}}).
Actual (emulator): HTTP 200, $.clientSecret = 'ZNzXedOdF8giyKPlB_61IUd7XXwcYNKOYbCBabjzABQgM4PB99w__17SnhWXJhDTj7ggcn1oV8r7SJ-Jf8MpfQeyJraWQiOiJrZXktMTc5Njc2MzEyNyIsImFsZyI6IkhTMzg0In0' — the header segment 'eyJraWQiOiJrZXktMTc5Njc2MzEyNyIsImFsZyI6IkhTMzg0In0' ({"kid":"key-1796763127","alg":"HS384"}) is at the END of the value.
Replay verdict: mismatch, divergence_key service=oidc|RegisterClient|status=200->200|keys=$.clientSecret, detail "$.clientSecret: value_mismatch".
Source: services/service-com-amazonaws-ssooidc-awsssooidcservice/src/state/client_credentials.rs:207-220 (`draw_secret` formats encode_base64url(material) then encode_base64url(protected_header)) and :114-121 (`client_secret_protected_header` decodes the tail).
The random bytes, the epoch second in the kid and the HMAC output differ every run and are NOT the requirement; the ordering of the header segment relative to the material is.

## Resolution: DECLINED — the premise above is inverted, and the member is a per-run value

Read this before acting on the "Fix" paragraph above: implementing it would be a REGRESSION.

1. The ORDER this report asks for is the opposite of the one AWS publishes. The only
   AWS-published instance of a `RegisterClient`-issued pair is this service's own
   `CreateToken` example (`smithy_query(query="operation",operation="CreateToken")`,
   `smithy.api#examples`), whose `clientSecret` is
   `VERYLONGSECRETeyJraWQiOiJrZXktMTU2NDAyODA5OSIsImFsZyI6IkhTMzg0In0` — the material
   placeholder FIRST and the base64url of `{"kid":…,"alg":"HS384"}` LAST, which is exactly
   what `ClientSecretKey::draw_secret` mints and what `client_secret_protected_header`
   reads. `ClientSecret` itself is a bare `@sensitive` string with no `@length` and no
   `@pattern`, so that example is the whole of what AWS states about the value's shape.
2. Flipping the two segments does not change the replay verdict: the step still diverges at
   `$.clientSecret` with the identical detail, so the divergence is not about the order of
   the segments at all. The recorded expectation is the fixture's redaction placeholder for
   one run's generated secret (`{{client_secret_basic}}`), which no value this emulator
   mints can equal.
3. `$.clientSecret` is therefore a per-run, server-generated credential: minted per
   registration, carrying the modelled type and the published form, unique, stored on the
   registration and still authenticating it on later calls. It is not fitted to a recording.

What landed instead is a test that pins the published form against the model FILE, so a
later reader does not have to take either account on trust:
`services/service-com-amazonaws-ssooidc-awsssooidcservice/tests/all/registration_secret_recorded_header.rs`
parses the shipped `smithy-model/*.json`, locates the header segment by decoding alone, and
requires every minted secret to carry its own header in the same place and member order.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture sso-oidc-register-public-client-basic, step task#1: POST /client/register to the oidc service with a public client registration (clientName set, clientType "public").
3. Read $.clientSecret from the 200 response and split off its leading base64url segment of base64url_length(16+48)=86 characters.
4. AWS: the value's LEADING segment base64url-decodes to the JSON object {"kid":"key-<epoch>","alg":"HS384"}. Emulator: the leading segment decodes to raw nonce/MAC bytes and the JSON header is found only at the tail of the string.
