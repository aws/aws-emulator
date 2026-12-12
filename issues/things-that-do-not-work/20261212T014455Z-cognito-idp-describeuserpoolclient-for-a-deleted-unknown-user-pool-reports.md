Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.describe-deleted-client-fails cognito-idp.op-contract-describe-user-pool-client cloudformation__cognito-idp.cfn-user-pool-client-properties-round-trip-and-removed-on-stack-delete
Issue-Key: cognito-idp.describe-deleted-client-fails|run#11|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Key: cognito-idp.op-contract-describe-user-pool-client|run#21|AssertionError|assert post_delete.get("Message") == want, f"expected message {want!r}, got {post_delete.get('Message')!r}"
Issue-Key: cloudformation__cognito-idp.cfn-user-pool-client-properties-round-trip-and-removed-on-stack-delete|run#27|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 72d552f74f28ecf21cb044f8863416e4299a58fc

# DescribeUserPoolClient for a deleted/unknown user pool reports a client-scoped ResourceNotFoundException instead of "User pool <id> does not exist."

> _Note: this issue was identified against the code base at commit `72d552f74f28ecf21cb044f8863416e4299a58fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUserPoolClient

## Description
Cause 1 of 1: DescribeUserPoolClient does not distinguish "the user pool does not exist" from "this pool holds no such app client". It collapses both into one lookup and words the refusal as a client-scoped message, so a client of a pool that has been deleted (either directly via DeleteUserPool or indirectly by deleting the CloudFormation stack that owns the AWS::Cognito::UserPool) is reported with the wrong message — and the message even names an app client id for a pool that no longer exists.

AWS: recorded behavior only for the exact wording (the Smithy model documents ResourceNotFoundException for DescribeUserPoolClient only as "This exception is thrown when the Amazon Cognito service can't find the requested resource", HTTP 404, and models no distinct error for a missing pool — Smithy: DescribeUserPoolClient input UserPoolId (UserPoolIdType, required, pattern ^[\w-]+_[0-9a-zA-Z]+$) + ClientId (ClientIdType, required, sensitive); errors include ResourceNotFoundException httpError 404). Cognito resolves the pool FIRST: when UserPoolId names no existing pool, DescribeUserPoolClient is refused with HTTP 404, Error.Code "ResourceNotFoundException" and Error.Message "User pool <UserPoolId> does not exist." — fixed text "User pool " ... " does not exist." with the pool id taken verbatim from the request; no app client id appears in it. Only when the pool DOES exist and the ClientId names no client of it is the refusal the client-scoped one, HTTP 404 / ResourceNotFoundException / "User pool client does not exist." (fixed text, no ids interpolated) — the emulator already matches that second form, which the same op-contract check asserts and passes immediately before the failing assertion.

Emulator: after the pool is deleted, DescribeUserPoolClient(UserPoolId=<deleted pool>, ClientId=<its former client>) is still refused as ResourceNotFoundException, but with Error.Message "User pool client <ClientId> does not exist in user pool <UserPoolId>." — a third wording that AWS uses for a client belonging to another pool, interpolating both the client id and the pool id. Replay output: expected 'User pool us-west-2_cd46e5e28 does not exist.', got 'User pool client a3665fcefe034118a5ecc4c043 does not exist in user pool us-west-2_cd46e5e28.' (and the same divergence with the ids of each other run).

Why: a client that keys on the refusal to tell "my pool is gone" from "my app client is gone" takes the wrong branch — tear-down/drift detection and CloudFormation-stack-deletion verification see a pool-level deletion reported as a client-level miss, so they conclude the pool still exists and keep polling or keep using the stale pool id. It also leaks an app client id (a sensitive member in the model) in a message about a pool that does not exist.

Fix: the DescribeUserPoolClient handler's lookup precondition and the message helper it uses — services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/describe_user_pool_client.rs resolves guard.pool(&input.user_pool_id).and_then(|pool| pool.clients.get(&input.client_id)) as ONE fallible lookup and hands every miss to state::app_client_lookup_refusal with APP_CLIENT_NOT_FOUND_MESSAGE. The pool lookup must be its own precondition that refuses with the pool-not-found sentence before the app client is consulted, with the client-scoped wordings reserved for a pool that exists.

Traces: cognito-idp.describe-deleted-client-fails and cognito-idp.op-contract-describe-user-pool-client (both under the `cognito-idp` heading) and cloudformation__cognito-idp.cfn-user-pool-client-properties-round-trip-and-removed-on-stack-delete (listed under the `cloudformation__cognito-idp` heading, but failing on the same cognito-idp DescribeUserPoolClient refusal after the stack that owns the pool is deleted — everything the CFN check asserts about the round-tripped client passed).

## Evidence
Expected (AWS): DescribeUserPoolClient against a pool id that no longer exists -> HTTP 404, Error.Code=ResourceNotFoundException, Error.Message="User pool <UserPoolId> does not exist." (pool id from the request).
Actual (emulator): HTTP 404, Error.Code=ResourceNotFoundException, Error.Message="User pool client <ClientId> does not exist in user pool <UserPoolId>."

Replay assertions:
- cognito-idp.describe-deleted-client-fails: AssertionError: expected message 'User pool us-west-2_cd46e5e28 does not exist.', got 'User pool client a3665fcefe034118a5ecc4c043 does not exist in user pool us-west-2_cd46e5e28.'
- cognito-idp.op-contract-describe-user-pool-client: AssertionError: expected message 'User pool us-west-2_f4c13b040 does not exist.', got 'User pool client 3a8bdb36b5854491a4e497d0aa does not exist in user pool us-west-2_f4c13b040.' (the earlier assertion in the same check, that an unknown 26-char ClientId in a LIVE pool yields "User pool client does not exist.", passed)
- cloudformation__cognito-idp.cfn-user-pool-client-properties-round-trip-and-removed-on-stack-delete: AssertionError: expected message 'User pool us-west-2_104fc06f3 does not exist.', got 'User pool client 3e57e5194d9a4438995c365e3d does not exist in user pool us-west-2_104fc06f3.'

The ids above are per-run values; the requirement is the fixed text plus the request's UserPoolId.

## Steps to Reproduce
1. CreateUserPool(PoolName=<any>) -> note UserPoolId.
2. CreateUserPoolClient(UserPoolId, ClientName=<any>) -> note ClientId.
3. DescribeUserPoolClient(UserPoolId, ClientId) -> succeeds (positive control).
4. DescribeUserPoolClient(UserPoolId, ClientId="0"*26) -> ResourceNotFoundException "User pool client does not exist." (correct today).
5. DeleteUserPool(UserPoolId).
6. DescribeUserPoolClient(UserPoolId, ClientId) -> emulator returns ResourceNotFoundException with "User pool client <ClientId> does not exist in user pool <UserPoolId>."; AWS returns "User pool <UserPoolId> does not exist."

Same via CloudFormation: deploy a stack with AWS::Cognito::UserPool + AWS::Cognito::UserPoolClient (Ref'ing the pool), wait for CREATE_COMPLETE, DeleteStack, wait for DELETE_COMPLETE, then DescribeUserPoolClient with the stack's pool id and client id.
