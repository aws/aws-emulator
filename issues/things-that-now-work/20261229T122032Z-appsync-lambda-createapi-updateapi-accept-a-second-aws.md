Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__lambda.event-api-second-lambda-authorizer-rejected
Issue-Key: appsync__lambda.event-api-second-lambda-authorizer-rejected|_refused_create#8|AssertionError|raise AssertionError(f"an Event API with two Lambda authorizers was created: {made!r}")
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# appsync__lambda: CreateApi/UpdateApi accept a second AWS_LAMBDA auth provider instead of refusing the duplicate auth type with BadRequestException

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
Cause 1 of 1: an Event API's eventConfig.authProviders may hold at most one entry per auth type, and in particular only one AWS_LAMBDA authorizer; the emulator accepts two.
AWS: Smithy: CreateApi = POST /v2/apis (code 200), input eventConfig: EventConfig (required) whose authProviders: AuthProviders is a required list of AuthProvider {authType (AuthenticationType, required), cognitoConfig, openIDConnectConfig, lambdaAuthorizerConfig}; modeled errors BadRequestException (client, httpError 400), ConcurrentModificationException (409), ServiceQuotaExceededException (402), UnauthorizedException (401), InternalFailureException (500). UpdateApi = POST /v2/apis/{apiId} takes the same required EventConfig and the same BadRequestException. An eventConfig naming two providers of the same authType — here two AWS_LAMBDA providers with different lambdaAuthorizerConfig.authorizerUri values — is refused 400 BadRequestException with the message "Event API configuration contains a duplicate auth type." (recorded behavior for the exact wording; the sentence is entirely fixed text and does not name the duplicated type or the API). The refused CreateApi creates nothing (the name does not appear in ListApis) and the refused UpdateApi changes nothing (GetApi still shows exactly the one original Lambda authorizer, which keeps admitting token publishes).
Emulator: the CreateApi is ACCEPTED — HTTP 200 with api.eventConfig.authProviders = [{authType: API_KEY}, {authType: AWS_LAMBDA, lambdaAuthorizerConfig: {authorizerUri: <first function arn>, authorizerResultTtlInSeconds: 0}}, {authType: AWS_LAMBDA, lambdaAuthorizerConfig: {authorizerUri: <second function arn>, authorizerResultTtlInSeconds: 0}}] — so the duplicate-auth-type validation does not exist at all and the check aborted at its first assertion ("an Event API with two Lambda authorizers was created"); the UpdateApi leg of the same rule was therefore never reached and is equally unverified.
Why: an Event API's authorization is resolved by auth type, so a second provider of the same type is ambiguous — a client (console wiring, CDK/CloudFormation template, a migration that swaps authorizer functions by appending the new one) that builds such a config is told by AWS to fix it before anything exists, but against the emulator it gets an API whose token requests may be authorized by either function, non-deterministically and differently from AWS. The client also cannot test its own handling of the duplicate refusal, and nothing proves the refused call left no API behind.
Fix: eventConfig validation shared by the CreateApi and UpdateApi handlers in the appsync service crate — reject an authProviders list containing more than one entry with the same authType with 400 BadRequestException "Event API configuration contains a duplicate auth type." before any Api is written or mutated.
Traces: appsync__lambda.event-api-second-lambda-authorizer-rejected.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: service appsync__lambda 54/55 (98%), 1 failed, not marked ALREADY FILED and not OWNED.

[mismatch] appsync__lambda.event-api-second-lambda-authorizer-rejected:
  File "check_appsync__lambda_event_api_second_lambda_authorizer_rejected.py", line 211, in run
    got = _refused_create(ctx, appsync, refused_name, _event_config(first_arn, second_arn))
  File "check_appsync__lambda_event_api_second_lambda_authorizer_rejected.py", line 135, in _refused_create
    raise AssertionError(f"an Event API with two Lambda authorizers was created: {made!r}")
  AssertionError: an Event API with two Lambda authorizers was created: {'apiId': '<26 chars>', 'name': 'sim2real-evtwo-<hex>', 'dns': {'HTTP': '127.0.0.1:<port>', 'REALTIME': '127.0.0.1:<port>'}, 'apiArn': 'arn:aws:appsync:us-west-2:<account>:apis/<apiId>', 'created': <ts>, 'xrayEnabled': False, 'eventConfig': {'authProviders': [{'authType': 'API_KEY'}, {'authType': 'AWS_LAMBDA', 'lambdaAuthorizerConfig': {'authorizerResultTtlInSeconds': 0, 'authorizerUri': 'arn:aws:lambda:us-west-2:<account>:function:sim2real-evtwo-<hex>'}}, {'authType': 'AWS_LAMBDA', 'lambdaAuthorizerConfig': {'authorizerResultTtlInSeconds': 0, 'authorizerUri': 'arn:aws:lambda:us-west-2:<account>:function:sim2real-evtwo-<hex>'}}], 'connectionAuthModes': [{'authType': 'API_KEY'}], 'defaultPublishAuthModes': [{'authType': 'API_KEY'}, {'authType': 'AWS_LAMBDA'}], 'defaultSubscribeAuthModes': [{'authType': 'API_KEY'}]}}

The check's expectation is `assert got == ("BadRequestException", "Event API configuration contains a duplicate auth type.")` for both the CreateApi and the later UpdateApi leg (module constant _DUPLICATE = "Event API configuration contains a duplicate auth type."), followed by `assert refused_name not in _api_names(appsync)`. The two authorizer functions and the IAM role are created successfully by Lambda/IAM first, so nothing in the setup diverges; the api ids, function names, account, host and ports above are per-run values and are not part of the requirement.

Model evidence (smithy_query operation=CreateApi,UpdateApi; shape=EventConfig,AuthProvider): CreateApi POST /v2/apis code 200, eventConfig required, errors BadRequestException(400)/ConcurrentModificationException(409)/ServiceQuotaExceededException(402)/UnauthorizedException(401)/InternalFailureException(500); EventConfig$authProviders : AuthProviders (required list) "A list of authorization providers."; AuthProvider$authType : AuthenticationType (required).

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay check appsync__lambda.event-api-second-lambda-authorizer-rejected.
2. Equivalently by hand: create an IAM role and two Lambda functions whose handler returns {"isAuthorized": true} for any token; then CreateApi(name=<n>, eventConfig={authProviders: [{authType: API_KEY}, {authType: AWS_LAMBDA, lambdaAuthorizerConfig: {authorizerUri: <fn1 arn>}}, {authType: AWS_LAMBDA, lambdaAuthorizerConfig: {authorizerUri: <fn2 arn>}}], connectionAuthModes: [{authType: API_KEY}], defaultPublishAuthModes: [{authType: API_KEY}, {authType: AWS_LAMBDA}], defaultSubscribeAuthModes: [{authType: API_KEY}]}).
3. Expect HTTP 400 BadRequestException with message "Event API configuration contains a duplicate auth type.", and ListApis showing no API named <n>. The emulator answers 200 and creates the API with both AWS_LAMBDA providers.
4. Then the rest of the check must also pass: CreateApi with only the FIRST Lambda authorizer succeeds; AddPermission + CreateChannelNamespace; a publish with any Authorization token to POST https://<api.dns.HTTP>/event is accepted (one successful entry); UpdateApi(apiId, name, eventConfig with both authorizers) is refused with the same 400 BadRequestException "Event API configuration contains a duplicate auth type."; GetApi still shows exactly [<fn1 arn>] as the Lambda authorizers; and a further token publish is still accepted.
