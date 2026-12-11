Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.id-token-and-m2m-token-are-refused-where-a-user-access-token-is-required
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.id-token-and-m2m-token-are-refused-where-a-user-access-token-is-required|run#30|AssertionError|assert read_error["Error"].get("Message") == expected_message, (
Issue-Commit: 560cabdd29fa60dd384273895544f5dac46cc261

# cognito-idp: a client_credentials (M2M) access token presented to GetUser/UpdateUserAttributes is refused with 'Invalid Access Token' instead of AWS's 'Access Token does not have required scopes'

> _Note: this issue was identified against the code base at commit `560cabdd29fa60dd384273895544f5dac46cc261`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetUser

## Description
Cause 1 of 1: the self-service, token-authorized user operations (GetUser and UpdateUserAttributes) do not distinguish the two refusal classes AWS distinguishes for a token that is not a user access token. The emulator collapses both onto one generic sentence, so an OAuth client_credentials token is reported as a malformed/invalid token rather than as a valid access token whose scopes do not authorize the call. Failing check: cognito-idp.id-token-and-m2m-token-are-refused-where-a-user-access-token-is-required.

AWS: Smithy GetUser{AccessToken @required, TokenModelType @pattern ^[A-Za-z0-9-_=.]+$, @sensitive} -> GetUserResponse models NotAuthorizedException (client, HTTP 403); UpdateUserAttributes models the same error. The model does not state the refusal text, so the wording below is recorded behavior only. AWS distinguishes by token class:
  - An ID token (token_use=id) presented where an access token is required is refused NotAuthorizedException with the message `Invalid Access Token` — entirely fixed text, no request- or state-derived parts.
  - A client_credentials/machine-to-machine access token (token_use=access, no `username` claim, scope set to exactly the requested resource-server scopes and therefore WITHOUT aws.cognito.signin.user.admin) is refused NotAuthorizedException with the message `Access Token does not have required scopes` — also entirely fixed text; AWS names neither the token nor the missing scope, so there are no variable parts to fill from the request or from pool state. The distinguishing input is the token's own claims (token_use, presence of a user/username claim, and the scope claim), not any value from a particular run.
  - In both classes the attempted mutation must not take effect: UpdateUserAttributes leaves the profile attribute at its prior value, observable through AdminGetUser.

Emulator: the error CODE is right for both classes (NotAuthorizedException, and the ID-token leg passes end to end), but the client_credentials leg is answered with the ID-token sentence. Replay: `AssertionError: GetUser must refuse a client_credentials access token with no user with message 'Access Token does not have required scopes', got 'Invalid Access Token'`. The same message is then served by UpdateUserAttributes on that token (the check asserts it on both operations; GetUser is reached first). The token itself is minted correctly — the preceding assertions on token_use=access, scope == <resource-server-id>/read, absence of aws.cognito.signin.user.admin and absence of a username claim all pass — so the defect is purely in how the authorization failure is classified and worded, not in token issuance.

Note: the FIXED issue 20261204T225653Z-cognito-idp-lambda-getuser-with-an-access-token.md asked for the opposite sentence (`Invalid Access Token`) for a USER access token whose aws.cognito.signin.user.admin scope a V2_0 pre-token-generation reply suppressed. That requirement is correct for that class, but the change appears to have been applied to the whole scope check, erasing the `Access Token does not have required scopes` class altogether. Both sentences must coexist, selected by token class: a token that is not a user access token at all (ID token, or a user access token whose admin scope was stripped) -> `Invalid Access Token`; a client_credentials token that carries no user -> `Access Token does not have required scopes`. This is not a reopen of that issue — its own check still passes — it is the second half of the same classification.

Why: the message is part of the refusal contract and is the only signal that separates "this credential is not a user access token" from "this is a valid access token whose scopes do not cover the call". A client written against AWS that branches on the text — to tell an M2M caller to use an admin API or request the aws.cognito.signin.user.admin scope, versus to re-authenticate because the token is unusable — takes the wrong branch and either loops on re-authentication that can never help, or surfaces an unknown error. Tests and log assertions matching AWS's wording do not reproduce.

Fix: the access-token authorization/scope check shared by the self-service user paths in the cognito-idp crate (the GetUser handler and the UpdateUserAttributes handler): classify the presented token before refusing — when it is a client_credentials token (token_use=access with no user/username claim) emit NotAuthorizedException with `Access Token does not have required scopes`, and keep `Invalid Access Token` for tokens that are not user access tokens. The no-effect guarantee for the refused UpdateUserAttributes must be preserved.

Traces: cognito-idp.id-token-and-m2m-token-are-refused-where-a-user-access-token-is-required (the ID-token leg, the positive control read/write with a real user access token, the token-claim assertions and the post-refusal write all pass; the check fails on the client_credentials refusal message).

## Evidence
Failing check cognito-idp.id-token-and-m2m-token-are-refused-where-a-user-access-token-is-required [mismatch]:
```
File "check_cognito_idp_id_token_and_m2m_token_are_refused_where_a_user_access_token_is_required.py", line 137, in run
  assert read_error["Error"].get("Message") == expected_message, (
AssertionError: GetUser must refuse a client_credentials access token with no user with message 'Access Token does not have required scopes', got 'Invalid Access Token'
```

Expected (AWS), for an access token obtained via GetClientToken/client_credentials on an M2M app client (token_use=access, scope == "<resource-server-identifier>/read", no username claim, no aws.cognito.signin.user.admin):
  - GetUser(AccessToken=<m2m token>) -> NotAuthorizedException, Message exactly `Access Token does not have required scopes` (fixed text; no variable parts).
  - UpdateUserAttributes(AccessToken=<m2m token>, ...) -> NotAuthorizedException, same Message, and the attribute is unchanged when read back via AdminGetUser.

Actual (emulator):
  - GetUser -> NotAuthorizedException, Message `Invalid Access Token`.
  - UpdateUserAttributes serves the same `Invalid Access Token` sentence for that token.

Passing legs that localise the defect (same check): error Code == "NotAuthorizedException" asserts true for both token classes; the ID-token leg's expected Message `Invalid Access Token` matches; token_use/scope/username-claim assertions on all three minted tokens pass; the control write with the real user access token lands and the post-refusal write still lands, so GetUser/UpdateUserAttributes are not broken for everyone.

## Steps to Reproduce
1. cognito-idp: CreateUserPool; CreateUserPoolClient(ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], GenerateSecret=false).
2. CreateResourceServer(Identifier=<rs-id>, Scopes=[{ScopeName=read}]); CreateUserPoolClient(GenerateSecret=true, ExplicitAuthFlows=[ALLOW_CLIENT_TOKEN_AUTH], AllowedOAuthFlows=[client_credentials], AllowedOAuthFlowsUserPoolClient=true, AllowedOAuthScopes=["<rs-id>/read"]).
3. AdminCreateUser(MessageAction=SUPPRESS) + AdminSetUserPassword(Permanent=true).
4. InitiateAuth(USER_PASSWORD_AUTH) -> AuthenticationResult.AccessToken (the positive control) and .IdToken.
5. GetClientToken(ClientId=<m2m>, Secret=<m2m secret>, Scopes=["<rs-id>/read"]) -> ClientAuthenticationResult.AccessToken. Its claims show token_use=access, scope="<rs-id>/read", no username claim.
6. GetUser(AccessToken=<the client_credentials token from step 5>).
   Expected: NotAuthorizedException with Message 'Access Token does not have required scopes'.
   Actual:   NotAuthorizedException with Message 'Invalid Access Token'.
7. UpdateUserAttributes(AccessToken=<same token>, UserAttributes=[{Name=given_name, Value=<anything>}]) -> same expected/actual message divergence; AdminGetUser confirms the attribute is unchanged (this part is correct).
8. Contrast: GetUser(AccessToken=<IdToken from step 4>) -> NotAuthorizedException 'Invalid Access Token' (correct today), and GetUser(AccessToken=<user AccessToken>) -> 200 with the username.
