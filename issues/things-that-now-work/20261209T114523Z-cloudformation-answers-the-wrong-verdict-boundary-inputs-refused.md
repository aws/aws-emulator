Issue-Source: trace-sweep-divergence
Issue-Trace: change-set-describe-name-and-token-length-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: change-set-describe-name-and-token-length-edges change-set-template-url-and-role-arn-length-edges cloudformation-describe-type-arn-length-and-type-enum-edges cloudformation-module-type-version-default-selection cloudformation-handler-progress-length-edges cloudformation-stack-set-operation-stop
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeChangeSet|2xx->4xx|$.DescribeChangeSetResponse
Issue-Key: cloudformation|DescribeChangeSet|2xx->4xx|status
Issue-Key: cloudformation|CreateChangeSet|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|CreateChangeSet|4xx->2xx|status
Issue-Key: cloudformation|DescribeType|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudformation|DescribeType|4xx->4xx|status
Issue-Key: cloudformation|RecordHandlerProgress|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|StopStackSetOperation|2xx->4xx|$.StopStackSetOperationResponse
Issue-Key: cloudformation|StopStackSetOperation|2xx->4xx|status
Issue-Related: 20261209T114523Z-cloudformation-validationerror-truncates-the-rejected-value-on-type-registry.md
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# CloudFormation answers the wrong verdict: boundary inputs refused, an over-long RoleARN accepted, refusals misclassified (6 causes)

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChangeSet

## Description
This bundle carries SIX causes in which the emulator reaches a different verdict than AWS for the same request: it refuses what AWS accepts, accepts what AWS refuses, or refuses with the wrong error class/message. All six must be closed before submitting.

Cause 1 of 6 — an input at exactly the modeled maximum is refused.
AWS: DescribeChangeSet's ChangeSetName is Smithy ChangeSetNameOrId @length min 1 max 1600 and its NextToken is @length max 1024; a value AT the bound satisfies the constraint, and the recorded response is 200 with the full DescribeChangeSetResult (CreationTime, StackName, Changes, ChangeSetName, DeploymentConfig, ExecutionStatus 'AVAILABLE', Status 'CREATE_COMPLETE', StackId, ChangeSetId, Tags).
Emulator: 400 and no DescribeChangeSetResponse at all — the bound is enforced as an exclusive limit (off-by-one), so the boundary value is rejected.
Why: a client that sizes its inputs to the documented maximum is refused outright; the whole read fails rather than returning a page.
Fix: the comparison in the shared length-constraint check (reject only when length > max / < min). Traces: change-set-describe-name-and-token-length-edges#task#4 (cluster also covers task#5).

Cause 2 of 6 — an over-long RoleARN is accepted.
AWS: CreateChangeSet.RoleARN is modeled @length 20..2048; the recorded response for the padded role ARN is 400 with Error.Type 'Sender', Error.Code 'ValidationError' and a message that quotes the submitted role ARN ('Role <roleArn> …').
Emulator: 200 — the change set is created and no refusal is emitted.
Why: an invalid IAM role silently becomes the change set's service role, so the client believes a request AWS rejects succeeded and discovers the bad role only at execution time.
Fix: CreateChangeSet's input validation for RoleARN (and the shared refusal message for it). Traces: change-set-template-url-and-role-arn-length-edges#task#4.

Cause 3 of 6 — a type ARN whose region does not match the request region is reported as a missing type.
AWS: DescribeType models errors CFNRegistryException (400) and TypeNotFoundException (404). For an ARN carrying a region other than the request's, the recorded response is 400 with Error.Code 'CFNRegistryException' and the message "ARN '<arn>' does not match service region <serviceRegion> and request region <requestRegion>" — fixed text with the submitted ARN and the two region names as variables.
Emulator: 404 with Error.Code 'TypeNotFoundException' and "The type '<Org::Svc::Name>' cannot be found." — it parses the ARN into a type name, fails the registry lookup and reports not-found.
Why: the client is told the extension does not exist when the real fault is a malformed/cross-region ARN, and the status class flips from 400 (fix your request) to 404 (register the type).
Fix: DescribeType's ARN parsing/validation, ahead of the registry lookup. Traces: cloudformation-describe-type-arn-length-and-type-enum-edges#task#2.

Cause 4 of 6 — the version-not-found refusal names the wrong subject.
AWS: SetTypeDefaultVersion answers 404 TypeNotFoundException with "The version '<versionId>' of Resource Type <typeName> cannot be found." — fixed text 'The version', 'of Resource Type', 'cannot be found.', with the requested VersionId and the type name as variables.
Emulator: "The type '<typeName>/<versionId>' cannot be found." — it reports the type as missing and splices the version into the type name.
Why: the type DOES exist (only the version does not), so the message misdirects the caller; status 404 and the code already match.
Fix: SetTypeDefaultVersion's not-found refusal in the type-registry handler. Traces: cloudformation-module-type-version-default-selection#task#13.

Cause 5 of 6 — an unmodeled StatusMessage length refusal pre-empts the bearer-token check.
AWS: RecordHandlerProgress models BearerToken as required (@length 1..128) and StatusMessage @length 0..1024, but the recorded response for a request carrying an unknown bearer token is 400 with the message "BearerToken '<token>' is invalid" — the token is resolved first and the StatusMessage bound is not surfaced as a constrained-member ValidationError.
Emulator: 400 '1 validation error detected: Value '<statusMessage>... [1025 bytes]' at 'statusMessage' failed to satisfy constraint: Member must have length less than or equal to 1024'.
Why: a resource provider whose callback token has expired is told its status text is too long, so it retries with a shorter message forever instead of re-acquiring a token.
Fix: RecordHandlerProgress's validation ordering (resolve and validate BearerToken before member-level constraints). Traces: cloudformation-handler-progress-length-edges#task#3.

Cause 6 of 6 — a stop request AWS honours is refused.
AWS: StopStackSetOperation answers 200 with an empty StopStackSetOperationResult (its modeled refusals are InvalidOperationException 400, OperationNotFoundException 404, StackSetNotFoundException 404).
Emulator: 400, with no StopStackSetOperationResponse in the body.
Why: the client cannot stop the stack-set operation and sees a hard client error for a request AWS accepts, so stack-set cancellation flows cannot complete. Hypothesis: the handler treats an operation that is no longer RUNNING as InvalidOperationException instead of acknowledging the stop.
Fix: StopStackSetOperation's state check in the stack-set operation handler. Traces: cloudformation-stack-set-operation-stop#task#9.

## Evidence
Cause 1 (change-set-describe-name-and-token-length-edges#task#4): expected status 200 with $.DescribeChangeSetResponse.DescribeChangeSetResult populated (Status 'CREATE_COMPLETE', ExecutionStatus 'AVAILABLE', Changes.member.ResourceChange.ResourceType 'AWS::CloudFormation::WaitConditionHandle'); actual status 400 and $.DescribeChangeSetResponse missing.
Cause 2 (change-set-template-url-and-role-arn-length-edges#task#4): expected status 400 with $.ErrorResponse = {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'Role arn:aws:iam::<account>:role/pppp… …'}}; actual status 200 and no ErrorResponse.
Cause 3 (cloudformation-describe-type-arn-length-and-type-enum-edges#task#2): expected status 400, Error.Code 'CFNRegistryException', Message "ARN '<arn>' does not match service region us-west-2 and request region us-west-2"; actual status 404, Error.Code 'TypeNotFoundException', Message "The type 'Exampleco::Edge::wwww…' cannot be found."
Cause 4 (cloudformation-module-type-version-default-selection#task#13, 404->404): expected "The version '99999999' of Resource Type Sim2Real4c9e1b7a::Registry::Topic::MODULE cannot be found."; actual "The type 'Sim2Real4c9e1b7a::Registry::Topic::MODULE/99999999' cannot be found."
Cause 5 (cloudformation-handler-progress-length-edges#task#3, 400->400): expected "BearerToken '<128-hex token>' is invalid"; actual "1 validation error detected: Value 'ssss…... [1025 bytes]' at 'statusMessage' failed to satisfy constraint: Member must have length less than or equal to 1024".
Cause 6 (cloudformation-stack-set-operation-stop#task#9): expected status 200 with $.StopStackSetOperationResponse = {'StopStackSetOperationResult': '', 'ResponseMetadata': {...}}; actual status 400 with no StopStackSetOperationResponse.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. change-set-describe-name-and-token-length-edges#task#4 — DescribeChangeSet with an input at exactly the modeled maximum length: recorded 200, emulator 400.
3. change-set-template-url-and-role-arn-length-edges#task#4 — CreateChangeSet with a RoleARN longer than 2048 characters: recorded 400 ValidationError naming the role, emulator 200.
4. cloudformation-describe-type-arn-length-and-type-enum-edges#task#2 — DescribeType with a type ARN whose region is not the request region: recorded 400 CFNRegistryException, emulator 404 TypeNotFoundException.
5. cloudformation-module-type-version-default-selection#task#13 — SetTypeDefaultVersion for an existing module type with VersionId 99999999: compare the 404 message.
6. cloudformation-handler-progress-length-edges#task#3 — RecordHandlerProgress with an unknown BearerToken and a 1025-character StatusMessage: recorded refusal names the BearerToken.
7. cloudformation-stack-set-operation-stop#task#9 — StopStackSetOperation: recorded 200 empty result, emulator 400.
