Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-create-login-branding-id-pattern-edges
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-create-login-branding-id-pattern-edges cognito-idp-delete-user-pool-client-id-length-bounds cognito-idp-delete-user-pool-client-id-pattern-bounds cognito-idp-describe-branding-by-client-id-length-edges cognito-idp-describe-branding-by-client-id-pattern-edges cognito-idp-describe-user-pool-client-id-length-bounds cognito-idp-list-client-secrets-id-pattern-edges list-user-pool-client-secrets-pool-and-client-id-length-edges delete-user-pool-client-secret-pool-and-client-id-pattern-edges update-user-pool-client-pool-and-client-id-pattern-edges cognito-idp-get-ui-customization-id-pattern-edges cognito-idp-set-ui-customization-id-pattern-edges cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|CreateManagedLoginBranding|4xx->4xx|$.__type
Issue-Key: cognito-idp|CreateManagedLoginBranding|4xx->4xx|$.message
Issue-Key: cognito-idp|CreateManagedLoginBranding|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|DeleteUserPoolClient|4xx->4xx|$.__type
Issue-Key: cognito-idp|DeleteUserPoolClient|4xx->4xx|$.message
Issue-Key: cognito-idp|DeleteUserPoolClient|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|4xx->4xx|$.__type
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|4xx->4xx|$.message
Issue-Key: cognito-idp|DescribeManagedLoginBrandingByClient|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|DescribeUserPoolClient|4xx->4xx|$.__type
Issue-Key: cognito-idp|DescribeUserPoolClient|4xx->4xx|$.message
Issue-Key: cognito-idp|DescribeUserPoolClient|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|ListUserPoolClientSecrets|4xx->4xx|$.__type
Issue-Key: cognito-idp|ListUserPoolClientSecrets|4xx->4xx|$.message
Issue-Key: cognito-idp|ListUserPoolClientSecrets|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|DeleteUserPoolClientSecret|4xx->4xx|$.__type
Issue-Key: cognito-idp|DeleteUserPoolClientSecret|4xx->4xx|$.message
Issue-Key: cognito-idp|DeleteUserPoolClientSecret|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|UpdateUserPoolClient|4xx->4xx|$.__type
Issue-Key: cognito-idp|UpdateUserPoolClient|4xx->4xx|$.message
Issue-Key: cognito-idp|UpdateUserPoolClient|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|GetUICustomization|4xx->4xx|$.__type
Issue-Key: cognito-idp|GetUICustomization|4xx->4xx|$.message
Issue-Key: cognito-idp|GetUICustomization|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|SetUICustomization|4xx->4xx|$.__type
Issue-Key: cognito-idp|SetUICustomization|4xx->4xx|$.message
Issue-Key: cognito-idp|SetUICustomization|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.__type
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.message
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# Identifier syntax validation runs before resource lookup on client-scoped operations

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUserPoolClient

## Description
SHARED FAULT (10 causes). Every Cognito user-pool operation that takes a UserPoolId and/or ClientId has a modelled syntactic constraint on those members, but AWS does NOT apply that constraint as a request-level refusal for these operations: it treats an identifier that cannot name an existing resource as a LOOKUP MISS and answers ResourceNotFoundException. The emulator instead short-circuits on the member's @length/@pattern and answers InvalidParameterException with a "N validation error(s) detected: Value '<value>' at '<memberName>' failed to satisfy constraint: ..." body. So for these ten operations the emulator returns the WRONG error class whenever the caller supplies an identifier that is merely wrong rather than merely malformed.

The requirement in each cause below is the same template: HTTP 400 with __type 'ResourceNotFoundException', header x-amzn-errortype naming ResourceNotFoundException, and a message whose FIXED text is "User pool client " ... " does not exist in user pool " ... "." (or the per-operation variants named below). Its VARIABLE parts are the ClientId and the UserPoolId taken verbatim from the request. Never the ids from one recording.

Cause 1 of 10: CreateManagedLoginBranding. AWS: Smithy CreateManagedLoginBranding.UserPoolId -> UserPoolIdType @length 1..55 @pattern ^[\w-]+_[0-9a-zA-Z]+$, ClientId -> ClientIdType @pattern ^[\w+]+$; errors include ResourceNotFoundException. Recorded response: 400, __type 'ResourceNotFoundException', message 'User pool client <clientId> does not exist in user pool <userPoolId>.' for a UserPoolId with no '_' separator. Emulator: 400 __type 'InvalidParameterException', message "1 validation error detected: Value '<userPoolId>' at 'userPoolId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w-]+_[0-9a-zA-Z]+", x-amzn-errortype 'InvalidParameterException:'. Traces: cognito-idp-create-login-branding-id-pattern-edges#task#3, #task#4.

Cause 2 of 10: DeleteUserPoolClient. AWS: Smithy DeleteUserPoolClient.UserPoolId @length 1..55; recorded response 400 __type 'ResourceNotFoundException', message 'User pool client <clientId> does not exist in user pool <userPoolId>.' for a 56-character UserPoolId. Emulator: 400 InvalidParameterException "1 validation error detected: Value '<userPoolId>' at 'userPoolId' failed to satisfy constraint: Member must have length less than or equal to 55". Traces: cognito-idp-delete-user-pool-client-id-length-bounds#task#3, cognito-idp-delete-user-pool-client-id-pattern-bounds#task#3, #task#5.

Cause 3 of 10: DescribeManagedLoginBrandingByClient. Same AWS shape constraints; recorded 400 ResourceNotFoundException 'User pool client <clientId> does not exist in user pool <userPoolId>.' for an over-length UserPoolId. Emulator: 400 InvalidParameterException with the length-constraint text. Traces: cognito-idp-describe-branding-by-client-id-length-edges#task#4, cognito-idp-describe-branding-by-client-id-pattern-edges#task#4, #task#5.

Cause 4 of 10: DescribeUserPoolClient. AWS: Smithy DescribeUserPoolClient errors list ResourceNotFoundException; recorded 400 ResourceNotFoundException 'User pool client <clientId> does not exist in user pool <userPoolId>.' Emulator: 400 InvalidParameterException length-constraint text on 'userPoolId'. Traces: cognito-idp-describe-user-pool-client-id-length-bounds#task#3.

Cause 5 of 10: ListUserPoolClientSecrets. Recorded 400 ResourceNotFoundException 'User pool client <clientId> does not exist in user pool <userPoolId>.' for a UserPoolId that violates ^[\w-]+_[0-9a-zA-Z]+$. Emulator: 400 InvalidParameterException pattern-constraint text on 'userPoolId'. Traces: cognito-idp-list-client-secrets-id-pattern-edges#task#3, #task#4, list-user-pool-client-secrets-pool-and-client-id-length-edges#task#3.

Cause 6 of 10: DeleteUserPoolClientSecret. Recorded 400 ResourceNotFoundException 'User pool client <clientId> does not exist in user pool <userPoolId>.' Emulator: 400 InvalidParameterException pattern-constraint text on 'userPoolId'. Traces: delete-user-pool-client-secret-pool-and-client-id-pattern-edges#task#5, #task#6.

Cause 7 of 10: UpdateUserPoolClient. Recorded 400 ResourceNotFoundException 'User pool client <clientId> does not exist in user pool <userPoolId>.' Emulator: 400 InvalidParameterException pattern-constraint text on 'userPoolId'. Traces: update-user-pool-client-pool-and-client-id-pattern-edges#task#3, #task#4.

Cause 8 of 10: GetUICustomization. AWS: Smithy GetUICustomization.ClientId -> ClientIdType @pattern ^[\w+]+$, errors include ResourceNotFoundException. Recorded 400 ResourceNotFoundException with the SHORTER fixed text 'User pool client <clientId> does not exist.' (no "in user pool" clause) when a ClientId contains a character outside the pattern. Emulator: 400 InvalidParameterException "1 validation error detected: Value '<clientId>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+]+". Traces: cognito-idp-get-ui-customization-id-pattern-edges#task#7.

Cause 9 of 10: SetUICustomization. Same as cause 8: recorded 400 ResourceNotFoundException 'User pool client <clientId> does not exist.'; emulator 400 InvalidParameterException clientId-pattern text. Traces: cognito-idp-set-ui-customization-id-pattern-edges#task#5.

Cause 10 of 10: ForgotPassword. AWS: Smithy ForgotPassword.ClientId -> ClientIdType @pattern ^[\w+]+$, errors include ResourceNotFoundException and UserNotFoundException. Recorded 400 ResourceNotFoundException with fixed text 'Username/client id combination not found.' (no variable part) when the ClientId cannot be resolved. Emulator: 400 InvalidParameterException "1 validation error detected: Value '<clientId>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+]+". Traces: cognito-idp-forgot-password-client-id-and-secret-hash-pattern-edges#task#7.

Emulator (all causes): the identifier constraint is enforced in the shared request-validation layer ahead of the handler, so the handler's resource lookup is never reached and ResourceNotFoundException is unreachable for these ops.

Why: SDK callers and IaC tools branch on the error code. A client that catches ResourceNotFoundException to mean "create it" or "treat as absent" sees InvalidParameterException instead, which every AWS SDK classifies as a non-retryable caller bug, so delete-if-exists and describe-then-create flows abort instead of taking the not-found branch. Error-code-driven cleanup against the emulator fails where it succeeds on AWS.

Fix: the shared Cognito request-validation layer must stop treating UserPoolId/ClientId @length and @pattern as request-level refusals for these operations; move identifier resolution failure into each operation's handler so it raises ResourceNotFoundException with the per-operation message template named above.

Traces: see the per-cause Traces lines; representative cognito-idp-create-login-branding-id-pattern-edges#task#3.

## Evidence
Representative (CreateManagedLoginBranding, cognito-idp-create-login-branding-id-pattern-edges#task#3):
Expected: 400, $.__type = 'ResourceNotFoundException', $.message = 'User pool client 2cb8fa618ae7487493adc3d0e8 does not exist in user pool edgecasewithoutseparator9.', x-amzn-errortype shaped as ResourceNotFoundException.
Actual:   400, $.__type = 'InvalidParameterException', $.message = "1 validation error detected: Value 'edgecasewithoutseparator9' at 'userPoolId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w-]+_[0-9a-zA-Z]+", x-amzn-errortype = 'InvalidParameterException:'.

Same expected-vs-actual substitution (ResourceNotFoundException -> InvalidParameterException + "N validation error(s) detected" body) on DeleteUserPoolClient, DescribeManagedLoginBrandingByClient, DescribeUserPoolClient, ListUserPoolClientSecrets, DeleteUserPoolClientSecret, UpdateUserPoolClient, GetUICustomization, SetUICustomization and ForgotPassword, across 20 replayed steps in 13 fixtures.

The identifier values quoted above are the recordings' values; the requirement is the message TEMPLATE with the request's own ClientId/UserPoolId substituted.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Representative: fixture cognito-idp-create-login-branding-id-pattern-edges, step task#3 - CreateManagedLoginBranding with a UserPoolId that does not match ^[\w-]+_[0-9a-zA-Z]+$ and a ClientId that names no client. Observe 400 InvalidParameterException with a "validation error detected" body instead of 400 ResourceNotFoundException 'User pool client <clientId> does not exist in user pool <userPoolId>.'.
3. Repeat for each cause's fixture#step listed in trace_ids: call the operation with a UserPoolId or ClientId that is syntactically out of bounds AND names no resource, and compare __type, x-amzn-errortype and message against the recording.
4. Re-replay all 10 bindings after the fix; all must return ResourceNotFoundException.
