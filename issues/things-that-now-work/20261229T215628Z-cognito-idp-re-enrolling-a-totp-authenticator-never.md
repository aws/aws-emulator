Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified|_totp#11|Timeout|time.sleep(30 - time.time() % 30 + 0.5) # fixed-wait: one use per 30 s TOTP step
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 3a239aba7e7554bd60a126ff9cdc86d0a069f651

# cognito-idp: re-enrolling a TOTP authenticator never completes — the AssociateSoftwareToken/VerifySoftwareToken replacement flow does not answer inside the replay budget

> _Note: this issue was identified against the code base at commit `3a239aba7e7554bd60a126ff9cdc86d0a069f651`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateSoftwareToken

## Description
Cause 1 of 1: a user already enrolled in (and preferring) software-token MFA cannot have its authenticator replaced — the second AssociateSoftwareToken / VerifySoftwareToken round and the SOFTWARE_TOKEN_MFA challenge that must follow it never complete; the replay is cut off at the harness budget (60.0s) with no response for the flow. Failing check id: cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified.

AWS: Smithy (com-amazonaws-cognitoidentityprovider): AssociateSoftwareToken output SecretCode (SecretCodeType, @length min 16, pattern ^[A-Za-z0-9]+$, sensitive); VerifySoftwareToken input UserCode (required, @length 6..6, pattern ^[0-9]+$) and output Status (VerifySoftwareTokenResponseType enum, value SUCCESS); VerifySoftwareToken errors include CodeMismatchException (client, httpError 400). Calling AssociateSoftwareToken again for a user that is already enrolled issues a NEW secret rather than returning the enrolled one, and a successful VerifySoftwareToken on that new secret REPLACES the user's registered authenticator. Recorded behavior: after the replacement, a fresh sign-in's SOFTWARE_TOKEN_MFA challenge answered with a code derived from the REPLACED secret is refused with HTTP 400, error code CodeMismatchException and message 'Invalid code received for user' (that whole sentence is the error class's fixed text — it carries no values from the request or state), while a code derived from the newly verified secret completes the challenge and AdminRespondToAuthChallenge returns an AuthenticationResult whose AccessToken resolves via GetUser to the same Username.

Emulator: the sequence never produces those responses. The check's only waits are pure clock waits on TOTP 30-second step boundaries (no polling of the emulator at all), so the whole flow — pool/client/user setup, the first association and verification, the second association and verification, and the two challenge answers — is cut off at the 60.0s replay budget, i.e. the emulator did not carry the flow to the point where the replaced secret is refused and the new one is accepted. Hypothesis: one of the calls on the re-enrollment path (AssociateSoftwareToken for a user whose software token is already verified, or the VerifySoftwareToken that must overwrite the stored secret) stalls or spins instead of answering promptly; nothing in the model or the recording states this, so it is labelled a hypothesis.

Why: a client that rotates or replaces an authenticator app (lost phone, re-enrollment) hangs instead of being served. It cannot learn that the old authenticator is dead (no CodeMismatchException at the challenge) and cannot sign in with the new one, so an MFA-rotation path that works against AWS is unusable against the emulator.

Fix: the AssociateSoftwareToken and VerifySoftwareToken handlers and the per-user software-token MFA state they mutate — a re-association for an already-verified user must mint and store a NEW pending secret, and its verification must atomically replace the registered secret (and leave the user's SOFTWARE_TOKEN_MFA preference intact) without blocking.

Traces: behavioral check cognito-idp.replaced-totp-secret-rejected-after-new-secret-verified (verdict mismatch, 'Check timed out after 60.0s'). Note: no open issue covers software-token re-enrollment; the nearest open cognito-idp issue, 20261102T111936Z-cognito-idp-response-payloads-diverge-read-paths-omit.md, is about read-path payloads reporting MFA state, not the replacement flow.

## Evidence
Expected (AWS, per recording + Smithy): AssociateSoftwareToken on an already-enrolled user -> 200 with a SecretCode different from the enrolled one; VerifySoftwareToken(UserCode) -> 200 Status='SUCCESS'; AdminRespondToAuthChallenge(ChallengeName='SOFTWARE_TOKEN_MFA', SOFTWARE_TOKEN_MFA_CODE=<code from the REPLACED secret>) -> HTTP 400 CodeMismatchException, message 'Invalid code received for user'; the same call with a code from the newly verified secret -> 200 with AuthenticationResult.AccessToken, and GetUser(AccessToken) -> Username equal to the signed-in user.
Actual (emulator): the check never reaches a verdict on any of those calls — the replay is terminated with 'Check timed out after 60.0s'. The check performs no emulator polling loops (its only sleeps are TOTP step boundaries), so the budget was consumed by the Cognito calls of the enrollment/replacement flow rather than by harness waiting on a condition.

## Steps to Reproduce
1. CreateUserPool; SetUserPoolMfaConfig(MfaConfiguration='OPTIONAL', SoftwareTokenMfaConfiguration={Enabled:true}); CreateUserPoolClient(ExplicitAuthFlows=['ALLOW_ADMIN_USER_PASSWORD_AUTH','ALLOW_REFRESH_TOKEN_AUTH']).
2. AdminCreateUser + AdminSetUserPassword(Permanent=true); AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) to get an AccessToken.
3. AssociateSoftwareToken(AccessToken) -> secret A; VerifySoftwareToken(AccessToken, UserCode=TOTP(A)) -> Status 'SUCCESS'; SetUserMFAPreference(SoftwareTokenMfaSettings={Enabled:true,PreferredMfa:true}).
4. AssociateSoftwareToken(AccessToken) again -> expect a NEW secret B (!= A); VerifySoftwareToken(AccessToken, UserCode=TOTP(B)) -> Status 'SUCCESS'.
5. AdminInitiateAuth again -> ChallengeName 'SOFTWARE_TOKEN_MFA'; AdminRespondToAuthChallenge with SOFTWARE_TOKEN_MFA_CODE=TOTP(A) -> expect 400 CodeMismatchException 'Invalid code received for user'.
6. Repeat the sign-in and answer with SOFTWARE_TOKEN_MFA_CODE=TOTP(B) -> expect tokens; GetUser(AccessToken) returns the same Username.
Observed: the flow does not complete; the replay is cut off at 60.0s.
