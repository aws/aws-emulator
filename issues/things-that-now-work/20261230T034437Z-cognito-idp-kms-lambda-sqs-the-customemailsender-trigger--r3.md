Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 5060d5109ce6a808382a9c22d13a27c65d9c6298

# cognito-idp__kms__lambda__sqs: the CustomEmailSender trigger is still never invoked, so the verified-email-alias-taken ConfirmSignUp scenario never gets a code and is ungraded

> _Note: this issue was identified against the code base at commit `5060d5109ce6a808382a9c22d13a27c65d9c6298`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
Cause 1 of 1: a user pool configured with `LambdaConfig.CustomEmailSender` never invokes that function, so no verification code is ever produced and the whole code-bearing sign-up/confirm flow is unreachable. Failing check id: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

AWS: recorded behavior (the Smithy model declares only the trigger's shape — `UserPoolType$LambdaConfig` / `LambdaConfigType$CustomEmailSender` (`CustomEmailLambdaVersionConfigType` with `LambdaVersion`=V1_0 and `LambdaArn`) and `LambdaConfigType$KMSKeyID`, "The ARN of an KMS key. Amazon Cognito uses the key to encrypt codes and temporary passwords sent to custom sender Lambda triggers"). With a CustomEmailSender configured, every code-bearing message is handed to that function instead of being emailed: SignUp invokes it with `triggerSource='CustomEmailSender_SignUp'`, `userName`, and `request.code` as an AWS Encryption SDK message the function decrypts under the pool's CMK. The decrypted six-digit code is the real credential — ConfirmSignUp with it succeeds, and when the pool's `AliasAttributes` include a verified email that another confirmed user already owns, ConfirmSignUp is refused `AliasExistsException` with the message `An account with the email already exists.` (fixed text; no request- or state-derived parts), while a wrong code is refused `CodeMismatchException` (`Invalid code provided, please request a code again.`).

Emulator: the function is never invoked. The check builds the whole estate successfully — CMK, SQS sink, execution role with kms:Decrypt + sqs:SendMessage, the sender function, CreateUserPool with `LambdaConfig={'CustomEmailSender': {'LambdaVersion': 'V1_0', 'LambdaArn': <fn>}, 'KMSKeyID': <key ARN>}`, the app client — and SignUp itself returns, but the trigger's queue stays empty: the poll raises `AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []`. `deliveries seen []` means not even a failed invocation reached the sink, i.e. nothing was dispatched at all.

Why: with a CustomEmailSender configured, that trigger is the ONLY place a code exists — there is no email path and no API that returns it. A client cannot complete ConfirmSignUp at all, so neither the success path nor the alias-collision refusal (`AliasExistsException`) nor the spent/wrong-code refusal (`CodeMismatchException`) can be reached; every custom-sender pool is effectively write-only.

Fix: Cognito IDP's user-pool trigger dispatch — invoke the configured CustomEmailSender function on every code-bearing flow (SignUp, ResendConfirmationCode, ForgotPassword, GetUserAttributeVerificationCode, the EMAIL_OTP challenge) with the code encrypted under the pool's `KMSKeyID` and the Encryption SDK encryption context, which in turn requires the Lambda invoke path to actually run the deployment package.

This is the same mechanism as the open issues 20261025T062108Z-cognito-idp-two-causes-verifyuserattribute-answers-501-notimplemented.md, 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md and 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md, but none of them carries this check's replay key, so it is filed here rather than left uncovered.

## Evidence
Replay of cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected:

    File "check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py", line 329, in sign_up
      got = _code_for(ctx, sqs, kms, queue_url, username, "CustomEmailSender_SignUp")
    File "...", line 155, in _code_for
      raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
    AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []

Expected: one SQS delivery per SignUp carrying `{"source": "CustomEmailSender_SignUp", "user": <username>, "code": <Encryption-SDK ciphertext>}` from the configured trigger, decryptable under the pool's KMSKeyID to a six-digit code; ConfirmSignUp with that code for a second user whose verified email alias is already held then refused with error code `AliasExistsException` and message `An account with the email already exists.`. Actual: zero deliveries — the trigger is never invoked, so no code exists and the refusal is never reached.

## Steps to Reproduce
1. CreateKey (symmetric CMK) and CreateQueue.
2. Create an execution role allowing kms:Decrypt on the key and sqs:SendMessage on the queue; CreateFunction for a handler that forwards `event['triggerSource']`, `event['userName']` and `event['request']['code']` to the queue; wait for State=Active.
3. CreateUserPool with AliasAttributes including the verified email alias and LambdaConfig = {'CustomEmailSender': {'LambdaVersion': 'V1_0', 'LambdaArn': <function arn>}, 'KMSKeyID': <key arn>}; CreateUserPoolClient.
4. SignUp a user with an email attribute, then poll the queue for a `CustomEmailSender_SignUp` delivery: nothing ever arrives (deliveries seen []).
5. Because no code is obtainable, ConfirmSignUp cannot be called with a valid code, so the AliasExistsException refusal (`An account with the email already exists.`) for a second user claiming the same verified email alias can never be observed.
