Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-provider-name-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-provider-name-validation resource-api-key-served-to-workload resource-payment-token-request-validation workload-token-exchanged-for-user-pool-jwt
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetWorkloadAccessToken|2xx->2xx|$.workloadAccessToken
Issue-Key: bedrock-agentcore|GetWorkloadAccessTokenForJWT|2xx->2xx|$.workloadAccessToken
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# Workload access tokens do not match the shape of AWS-issued JWTs

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkloadAccessToken

## Description
2 causes, one per operation that mints a workload access token. Both return a token whose SHAPE differs from the recorded AWS token, so the step's shape assertion fails (this is not a per-run value difference: the assertion does not pin the token's bytes).

Shared AWS facts: Smithy: GetWorkloadAccessToken / GetWorkloadAccessTokenForJWT output workloadAccessToken is @required, @sensitive, target WorkloadIdentityTokenType with @length 1..131072 and no @pattern. The model does pin the shape of a JWT elsewhere in the same API: GetWorkloadAccessTokenForJWT.userToken (UserTokenType) carries @pattern ^[A-Za-z0-9-_=]+.[A-Za-z0-9-_=]+.[A-Za-z0-9-_=]+$ — three NON-EMPTY dot-separated base64url segments. The recorded AWS token has that form, i.e. a non-empty signature segment and a header naming a real signing algorithm.
Emulator (shared): the returned token decodes to header {"alg":"none","typ":"JWT"} and ends in a trailing '.', i.e. its third (signature) segment is EMPTY — an unsigned token of two populated segments.
Why (shared): the token is the credential the caller then presents as workloadIdentityToken to GetResourceApiKey / GetResourcePaymentToken, and a client (or any library that refuses alg=none / requires a signature segment before sending a bearer token) rejects it outright, so a flow that works against AWS fails here. Anything validating the token's form sees a structure AWS never emits.
Fix (shared): the workload-identity token minting helper used by the bedrock-agentcore identity handlers — emit a token with a signing algorithm in the header and a non-empty signature segment.

Cause 1 of 2: GetWorkloadAccessToken.
Emulator: 200 with $.workloadAccessToken an alg=none, empty-signature JWT (payload carries iss/aud/sub/workloadName/iat/exp/jti).
Fix: as shared, via the GetWorkloadAccessToken handler.
Traces: resource-api-key-provider-name-validation#task#3 (cluster also covers resource-api-key-served-to-workload#task#3 and resource-payment-token-request-validation#task#3).

Cause 2 of 2: GetWorkloadAccessTokenForJWT.
Emulator: 200 with the same alg=none, empty-signature token shape after exchanging a user-pool JWT.
Fix: as shared, via the GetWorkloadAccessTokenForJWT handler.
Traces: workload-token-exchanged-for-user-pool-jwt#task#7 (cluster also covers task#8 of that fixture).

## Evidence
Replay of simparity-wire-aws-v1. Both clusters are 200->200 with the single key $.workloadAccessToken reported as "value_mismatch (expected '<shaped-not-asserted>', got 'eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.<payload>.')" — the expected side is a SHAPE assertion, and the actual token's base64url header decodes to {"alg":"none","typ":"JWT"} with an empty trailing signature segment. Model: UserTokenType in the same service pins a JWT to three non-empty dot-separated base64url segments.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay resource-api-key-provider-name-validation step task#3 (GetWorkloadAccessToken) and base64url-decode $.workloadAccessToken's first segment: it is {"alg":"none","typ":"JWT"}, and the token ends with '.' (no signature).
3. Replay workload-token-exchanged-for-user-pool-jwt step task#7 (GetWorkloadAccessTokenForJWT): same token shape.
