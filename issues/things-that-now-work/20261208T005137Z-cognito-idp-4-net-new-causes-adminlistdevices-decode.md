Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-list-devices-empty-pagination-token-rejected cognito-idp.admin-respond-to-auth-challenge-oversized-challenge-response-rejected cognito-idp.create-terms-unknown-language-link-key-rejected cognito-idp.initiate-auth-context-ip-address-over-131072-chars-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-list-devices-empty-pagination-token-rejected|run#14|AssertionError|assert neighbour == (
Issue-Key: cognito-idp.admin-respond-to-auth-challenge-oversized-challenge-response-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was accepted; response keys {sorted(out)!r}")
Issue-Key: cognito-idp.create-terms-unknown-language-link-key-rejected|_refusal#12|AssertionError|raise AssertionError(f"the request was accepted, but should have been refused: {got!r}")
Issue-Key: cognito-identity-provider|InitiateAuth|InvalidParameterException
Issue-Commit: 387fb7fe1e496600e7a56818c2f43cce731b0670

# cognito-idp: 4 net-new causes — AdminListDevices decode-error message, 131072-char NEW_PASSWORD accepted, CreateTerms Links without cognito:default accepted, InitiateAuth refuses any UserContextData.IpAddress

> _Note: this issue was identified against the code base at commit `387fb7fe1e496600e7a56818c2f43cce731b0670`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
REOPENS 20261128T150754Z-cognito-idp-request-validation-refusal-messages-diverge-from.md: its fix left the call refused. That issue's Cause 6 (AdminListDevices pagination token) and Cause 9 (InitiateAuth UserContextData) were closed, but both operations are still refused where AWS answers differently — Cause 1 and Cause 4 below reopen exactly those two. Causes 2 and 3 are net-new acceptance defects on the same service. Four causes in total, each with its own failing check id.

Cause 1 of 4 (reopens the file above): AdminListDevices refuses an in-bounds but undecodable PaginationToken with the wrong message.
AWS: Smithy AdminListDevices.PaginationToken -> SearchPaginationTokenType with @length min 1 and @pattern ^[\S]+$; modelled error InvalidParameterException (HTTP 400). A token that SATISFIES those bounds (e.g. any single non-whitespace character) therefore passes request validation and is then decoded; a token that does not decode is refused 400 InvalidParameterException with the message "Pagination token exception in operation 'ListDevices': decoding error; possible tampering detected". Fixed text: "Pagination token exception in operation '<op>': decoding error; possible tampering detected"; the only variable part is the quoted operation name, which for the admin wrapper is the underlying listing operation ListDevices. The empty-token leg (two aggregated validation errors naming 'paginationToken') now matches, and the listing itself still answers an empty Devices list with no PaginationToken.
Emulator: refuses the same one-character token 400 InvalidParameterException "Invalid pagination token provided" — the generic opaque-token sentence, with no operation name and no decoding/tampering text.
Why: a client or SDK retry/paging layer that distinguishes a tampered/undecodable continuation token from other InvalidParameterException refusals by its documented text never recognises it, and the operation the token belonged to is no longer named in the error.
Fix: the pagination-token decode-failure path reached from the AdminListDevices handler (the shared pagination-token decoder's message), which must word the failure per operation rather than emitting one generic sentence.
Traces: cognito-idp.admin-list-devices-empty-pagination-token-rejected.

Cause 2 of 4: AdminRespondToAuthChallenge accepts a NEW_PASSWORD at the ChallengeResponses map-value ceiling and completes sign-in.
AWS: Smithy ChallengeResponsesType is a map whose value is StringType with @length 0..131072, so a value of exactly 131072 characters PASSES request validation (the 131073-character leg is correctly refused with the aggregated map-value constraint message, and that leg passes today). The value then reaches the password policy, where a password far above the 256-character password maximum is refused 400 InvalidParameterException "Invalid attributes given, new password is too long" — fixed text with no variable part. The refusal does not spend the session: the user stays FORCE_CHANGE_PASSWORD and a subsequent valid NEW_PASSWORD on the SAME session completes sign-in and moves the user to CONFIRMED.
Emulator: accepts the 131072-character NEW_PASSWORD with HTTP 200, returning AuthenticationResult/ChallengeParameters — i.e. it issues tokens and sets a password AWS would never store.
Why: a client can drive the pool into a state AWS cannot hold (a 131072-character password), the user's status transition happens on a request AWS rejects, and code that expects to be told the new password is too long instead receives valid tokens.
Fix: the NEW_PASSWORD_REQUIRED branch of the AdminRespondToAuthChallenge handler must apply the password-length ceiling (and the rest of the password policy) after the modelled map-value length check, before mutating the user or minting tokens.
Traces: cognito-idp.admin-respond-to-auth-challenge-oversized-challenge-response-rejected.

Cause 3 of 4: CreateTerms accepts a Links map that omits the cognito:default entry.
AWS: Smithy LinksType is a map of size 1..13 whose keys match ^cognito:(default|dutch|english|french|spanish|german|bahasa-indonesia|italian|japanese|korean|portuguese-brazil|chinese-(simplified|traditional))$ and whose values are LinkUrlType (@length 1..1024). A key that passes that grammar but a map that carries NO cognito:default entry is refused — recorded behavior only, the model states no such requirement — with HTTP 400 InvalidParameterException and the message "'cognito:default' entry is required" (entirely fixed text; the quoted key is the required default language key, not a request value). Nothing is stored: ListTerms for the pool stays empty after the refusal. The unlisted-language-key leg of the same check now matches.
Emulator: returns HTTP 200 with a Terms document whose Links holds only the single non-default language entry, and persists it (the response carries TermsId/UserPoolId/ClientId/TermsSource LINK/Enforcement NONE and both dates).
Why: terms documents with no default localization exist in state, so managed login has no fallback page for a locale that is not listed; a client that relies on the refusal to catch an incomplete localization set silently ships the broken document.
Fix: CreateTerms request validation in its handler (and the same rule in UpdateTerms) — after the modelled map key/value constraints, require the cognito:default key and refuse before writing state.
Traces: cognito-idp.create-terms-unknown-language-link-key-rejected.

Cause 4 of 4 (reopens the file above): InitiateAuth refuses every sign-in that carries UserContextData.IpAddress, including in-bounds values AWS accepts.
AWS: Smithy UserContextDataType.IpAddress targets StringType with @length 0..131072 and is documented "The source IP address of your user's device." A USER_PASSWORD_AUTH sign-in whose IpAddress is WITHIN that bound is accepted: HTTP 200 with AuthenticationResult, and the returned AccessToken resolves the signing user through GetUser. That holds at the two bound edges and for an ordinary address — the empty string (the modelled minimum) and a 131072-character value both return tokens. Only a value ABOVE the maximum is refused, 400 InvalidParameterException "1 validation error detected: Value at 'userContextData.ipAddress' failed to satisfy constraint: Member must have length less than or equal to 131072" (fixed text; the member path and the limit come from the model, and the value is suppressed because UserContextDataType is @sensitive).
Emulator: refuses the at-limit sign-in with 400 InvalidParameterException "Cannot use IP Address passed into UserContextData". The previous fix reordered validation but left this semantic refusal firing for an IpAddress inside the modelled bound, so NO InitiateAuth call carrying UserContextData.IpAddress can succeed and the over-limit length refusal is still unreachable.
Why: any client that forwards threat-protection context data (the documented purpose of UserContextData) cannot sign a user in at all — a hard data-plane regression, not just a message mismatch — and the length error that AWS returns for an oversized value is never produced.
Fix: the InitiateAuth handler's UserContextData handling — accept an IpAddress inside the modelled bound (treat it as context, not as a forbidden field) and let the modelled length check produce the only refusal.
Traces: cognito-idp.initiate-auth-context-ip-address-over-131072-chars-rejected.

## Evidence
Cause 1 — AdminListDevices(UserPoolId=<pool>, Username=<user>, Limit=5, PaginationToken="x") on a device-tracking pool. Expected ('InvalidParameterException', "Pagination token exception in operation 'ListDevices': decoding error; possible tampering detected"); got ('InvalidParameterException', 'Invalid pagination token provided'). The empty-token leg immediately before it (expecting the two aggregated 'paginationToken' validation errors) passed, so only the decode-failure wording diverges.

Cause 2 — AdminRespondToAuthChallenge(ChallengeName='NEW_PASSWORD_REQUIRED', ChallengeResponses={'USERNAME': <user>, 'NEW_PASSWORD': 'Aa1!' + 'x'*131068}) i.e. exactly 131072 characters. Expected ('InvalidParameterException', 'Invalid attributes given, new password is too long'); got HTTP 200 with response keys ['AuthenticationResult', 'ChallengeParameters', 'ResponseMetadata'] (AssertionError: "the call was accepted; response keys [...]"). The 131073-character leg before it was refused correctly.

Cause 3 — CreateTerms(UserPoolId=<pool>, ClientId=<client>, TermsName='privacy-policy', TermsSource='LINK', Enforcement='NONE', Links={'cognito:dutch': 'https://privacy.example.com/nl/notice'}). Expected ('InvalidParameterException', "'cognito:default' entry is required") and ListTerms still empty; got HTTP 200 and a stored Terms document with Links={'cognito:dutch': 'https://privacy.example.com/nl/notice'} (TermsId/ClientId/CreationDate/LastModifiedDate all populated).

Cause 4 — InitiateAuth(ClientId=<client>, AuthFlow='USER_PASSWORD_AUTH', AuthParameters={'USERNAME': <user>, 'PASSWORD': <permanent password>}, UserContextData={'IpAddress': '7'*131072}). Expected HTTP 200 with AuthenticationResult whose AccessToken resolves the user via GetUser; got botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the InitiateAuth operation: Cannot use IP Address passed into UserContextData. The check never reaches its empty-IpAddress, over-limit and plain-address legs.

## Steps to Reproduce
1. Replay the four check ids in trace_ids against the emulator; each stands up its own user pool and app client.
2. Cause 1: CreateUserPool with DeviceConfiguration set, AdminCreateUser, then AdminListDevices(Limit=5, PaginationToken="x") — compare Error.Message with "Pagination token exception in operation 'ListDevices': decoding error; possible tampering detected".
3. Cause 2: CreateUserPool (AdminCreateUserConfig.AllowAdminCreateUserOnly=true) + app client with ALLOW_ADMIN_USER_PASSWORD_AUTH, AdminCreateUser with a TemporaryPassword, AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH to get the NEW_PASSWORD_REQUIRED session, then AdminRespondToAuthChallenge with a NEW_PASSWORD of exactly 131072 characters; it must be refused InvalidParameterException 'Invalid attributes given, new password is too long', the user must stay FORCE_CHANGE_PASSWORD, and the same session must still accept a valid password.
4. Cause 3: CreateUserPool (ESSENTIALS) + CreateUserPoolClient, then CreateTerms with Links={'cognito:dutch': 'https://privacy.example.com/nl/notice'} — it must be refused "'cognito:default' entry is required" and ListTerms must stay empty.
5. Cause 4: CreateUserPool + app client with ALLOW_USER_PASSWORD_AUTH, AdminCreateUser, AdminSetUserPassword(Permanent=true), then InitiateAuth USER_PASSWORD_AUTH with UserContextData={'IpAddress': '7'*131072} — it must return AuthenticationResult; repeat with IpAddress='' and IpAddress='192.0.2.44' (both accepted) and with '7'*131073 (refused with the 'userContextData.ipAddress' length validation error).
