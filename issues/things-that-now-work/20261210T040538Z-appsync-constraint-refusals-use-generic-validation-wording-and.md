Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-create-graphql-api-field-log-level-enum
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-create-graphql-api-field-log-level-enum appsync-update-graphql-api-user-pool-default-action-outside-enum appsync-list-channel-namespaces-max-results-range list-apis-next-token-whitespace-pattern appsync-create-resolver-sync-conflict-handler-outside-enum appsync-update-type-name-definition-mismatch
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateGraphqlApi|4xx->4xx|$.message
Issue-Key: appsync|CreateGraphqlApi|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|UpdateGraphqlApi|4xx->4xx|$.message
Issue-Key: appsync|UpdateGraphqlApi|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|ListChannelNamespaces|4xx->4xx|$.message
Issue-Key: appsync|ListChannelNamespaces|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|ListApis|4xx->4xx|$.message
Issue-Key: appsync|ListApis|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|CreateResolver|4xx->4xx|$.message
Issue-Key: appsync|UpdateType|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 59bd2875552ef850896da693925331eb8409aaad

# AppSync constraint refusals use generic validation wording and an unmodeled ValidationException instead of AppSync's own messages

> _Note: this issue was identified against the code base at commit `59bd2875552ef850896da693925331eb8409aaad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGraphqlApi

## Description
Six distinct net-new root causes, all in how the AppSync emulator WORDS and CLASSIFIES a refusal whose HTTP status it already gets right (400 in every case). 6 causes in this issue; all six must be closed before submitting.

Related but NOT covering: the open issue 20261029T174359Z-appsync-control-plane-error-semantics-not-found-bad.md describes a ValidationException-for-BadRequestException defect and a validation-message-format defect, but it is a behavioral issue grounded in a disjoint set of check ids (CreateGraphqlApi `visibility`, ListTagsForResource `resourceArn`, PutGraphqlApiEnvironmentVariables, GetDomainName) and carries none of the replay keys below. Each cause here is a different operation/member and must be closed on its own.

=== Cause 1 of 6: CreateGraphqlApi logConfig.fieldLogLevel outside the enum ===
AWS: Smithy (appsync) CreateGraphqlApi — POST /v1/apis, logConfig targets LogConfig whose fieldLogLevel targets the enum FieldLogLevel with values [NONE, ERROR, ALL, INFO, DEBUG]; the operation models BadRequestException|400, ApiLimitExceededException|400, ConcurrentModificationException|409, InternalFailureException|500, LimitExceededException|429, UnauthorizedException|401 — and NO ValidationException. Recorded behavior for a fieldLogLevel outside that set is 400 with the message 'The fieldLogLevel is invalid. Please refer to the documentation for more details.' — that message is entirely FIXED text: it names the member and nothing from the request (no submitted value, no value set).
Emulator: 400 with x-amzn-errortype 'ValidationException' and the generic framework message "1 validation error detected: Value at 'logConfig.fieldLogLevel' failed to satisfy constraint: Member must satisfy enum value set: [NONE, ERROR, ALL, INFO, DEBUG]".
Why: ValidationException is not in this operation's modeled error set, so no generated SDK models it — a client's `except BadRequestException` never matches and the call surfaces as an unmodeled error; and tooling matching AppSync's documented per-member sentence never matches either.
Fix: the enum validation for logConfig in the CreateGraphqlApi handler (and the shared constraint-to-error mapping that chooses ValidationException) must raise the modeled BadRequestException carrying AppSync's per-member sentence.
Traces: appsync-create-graphql-api-field-log-level-enum#task#3.

=== Cause 2 of 6: UpdateGraphqlApi userPoolConfig.defaultAction outside the enum ===
AWS: Smithy (appsync) UpdateGraphqlApi — POST /v1/apis/{apiId}, userPoolConfig targets UserPoolConfig whose defaultAction targets the enum DefaultAction with values [ALLOW, DENY]; the operation models AccessDeniedException|403, BadRequestException|400, ConcurrentModificationException|409, InternalFailureException|500, NotFoundException|404, UnauthorizedException|401 — and NO ValidationException. Recorded behavior for a defaultAction outside that set is 400 with the message 'Invalid default effect type PERMIT given.' — fixed text 'Invalid default effect type ' + the SUBMITTED defaultAction value taken from the request + ' given.' (here 'PERMIT'; the literal PERMIT is one recording's value filling that slot, not part of the template).
Emulator: 400 with x-amzn-errortype 'ValidationException' and "1 validation error detected: Value at 'userPoolConfig.defaultAction' failed to satisfy constraint: Member must satisfy enum value set: [ALLOW, DENY]".
Why: same unmodeled-error-code problem as Cause 1, plus the message loses the echoed value that AWS deliberately includes for this class, so a caller cannot tell WHICH effect type it sent was rejected.
Fix: the userPoolConfig enum validation in the UpdateGraphqlApi handler — modeled BadRequestException and AWS's 'Invalid default effect type <value> given.' template.
Traces: appsync-update-graphql-api-user-pool-default-action-outside-enum#task#3.

=== Cause 3 of 6: ListChannelNamespaces maxResults above its range ===
AWS: Smithy (appsync) ListChannelNamespaces — GET /v2/apis/{apiId}/channelNamespaces, maxResults is an httpQuery member targeting MaxResults (@range min 0 max 25, default 0); models BadRequestException|400, InternalFailureException|500, NotFoundException|404, UnauthorizedException|401. Recorded behavior for a maxResults above the ceiling is 400 BadRequestException with "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 25" — fixed text '1 validation error detected: Value at ' + the member name + ' failed to satisfy constraint: Member must have value less than or equal to ' + the modeled ceiling; no submitted value is echoed.
Emulator: 400 BadRequestException with the hand-written sentence 'maxResults must be greater than 0 and less than or equal to 25.'
Why: the code and status are right but the message is not AWS's for this class, so gates and clients that parse the standard constraint frame (member name and limit) get nothing; the emulator's wording also asserts a lower bound ('greater than 0') that the model does not state (@range min is 0).
Fix: the maxResults range check in the ListChannelNamespaces handler must emit the modeled constraint frame instead of prose.
Traces: appsync-list-channel-namespaces-max-results-range#task#4 (and #task#6).

=== Cause 4 of 6: ListApis nextToken failing its pattern is reported as an internal pagination-codec error ===
AWS: Smithy (appsync) ListApis — GET /v2/apis, nextToken is an httpQuery member targeting PaginationToken (@length 1-65536, @pattern ^[\S]+$); models BadRequestException|400, InternalFailureException|500, UnauthorizedException|401. Recorded behavior for a nextToken containing whitespace is 400 BadRequestException with "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\S]+" — fixed frame, with the member name and the pattern as AWS publishes it (UNANCHORED: no ^...$), and no echoed value.
Emulator: 400 BadRequestException with "Pagination token exception in operation 'ListApis': invalid payload wrapping schema -23128" — an internal codec diagnostic naming an opaque negative schema number.
Why: the request never reaches the pagination codec on AWS — it fails input validation first. The emulator's message exposes emulator internals (a 'payload wrapping schema' id) that no AWS client can interpret, and it hides the fact that the caller's token was syntactically invalid.
Fix: the nextToken pattern/length validation must run in the ListApis handler's input validation BEFORE the pagination token is decoded, and emit the modeled constraint frame.
Traces: list-apis-next-token-whitespace-pattern#task#1.

=== Cause 5 of 6: CreateResolver with a syncConfig on a non-DynamoDB data source reports the wrong precondition ===
AWS: Smithy (appsync) CreateResolver — POST /v1/apis/{apiId}/types/{typeName}/resolvers, syncConfig targets SyncConfig (conflictHandler/conflictDetection/lambdaConflictHandlerConfig); models BadRequestException|400 among others. Recorded behavior when syncConfig is supplied for a resolver whose data source is not a DynamoDB data source is 400 with the fixed message 'SyncConfig can only be specified for a resolver attached to a DynamoDB data source.' — entirely fixed text, no request values.
Emulator: 400 with 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.' — the message for a DIFFERENT precondition (a DynamoDB data source that exists but has versioning off).
Why: the two preconditions are distinct and a caller acts on them differently — AWS's message says 'change the data source TYPE', the emulator's says 'enable versioning on this data source'. A client following the emulator's diagnosis edits a setting that does not exist on a non-DynamoDB data source and never converges.
Fix: the syncConfig precondition checks in the CreateResolver handler must test data-source TYPE first and carry its own message, with the versioned-items message reserved for a DynamoDB data source lacking versioning.
Traces: appsync-create-resolver-sync-conflict-handler-outside-enum#task#5.

=== Cause 6 of 6: UpdateType reports a typeName pattern violation where AWS reports the definition/name mismatch ===
AWS: Smithy (appsync) UpdateType — POST /v1/apis/{apiId}/types/{typeName}, typeName is an httpLabel targeting ResourceName (@length 1-65536, @pattern ^[_A-Za-z][_0-9A-Za-z]*$), definition is a plain String, format targets the required enum TypeDefinitionFormat [SDL, JSON]; models BadRequestException|400 among others. Recorded behavior when the typeName in the path does not match the type named inside the submitted SDL definition is 400 with the fixed message 'Type name mismatch between type definition and request.' — entirely fixed text. Notably AWS returns this EVEN when the path typeName also violates the modeled ResourceName pattern (the recording's path label begins with a digit), i.e. AWS does not enforce that pattern on this label ahead of the consistency check.
Emulator: 400 with "1 validation error detected: Value '9Kettle' at 'typeName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[_A-Za-z][_0-9A-Za-z]*$" — it refuses on the label pattern instead, echoes the submitted value (AWS does not echo values for this frame) and prints the anchored pattern.
Why: the caller's actual mistake (the SDL declares a different type name than the path) is never reported, so a client fixing the reported problem (renaming to satisfy the charset) still fails, now for the unreported reason.
Fix: the UpdateType handler's validation order — skip the ResourceName pattern enforcement on the {typeName} label and run the definition/path name-consistency check, emitting AWS's fixed mismatch message.
Traces: appsync-update-type-name-definition-mismatch#task#4.

## Evidence
Cause 1 — appsync-create-graphql-api-field-log-level-enum#task#3, CreateGraphqlApi, status 400 expected and 400 actual: $.message expected 'The fieldLogLevel is invalid. Please refer to the documentation for more details.', got "1 validation error detected: Value at 'logConfig.fieldLogLevel' failed to satisfy constraint: Member must satisfy enum value set: [NONE, ERROR, ALL, INFO, DEBUG]"; $headers.x-amzn-errortype actual 'ValidationException' (unmodeled for this operation).
Cause 2 — appsync-update-graphql-api-user-pool-default-action-outside-enum#task#3, UpdateGraphqlApi, 400 vs 400: $.message expected 'Invalid default effect type PERMIT given.', got "1 validation error detected: Value at 'userPoolConfig.defaultAction' failed to satisfy constraint: Member must satisfy enum value set: [ALLOW, DENY]"; x-amzn-errortype actual 'ValidationException'.
Cause 3 — appsync-list-channel-namespaces-max-results-range#task#4 and #task#6, ListChannelNamespaces, 400 vs 400: $.message expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 25", got 'maxResults must be greater than 0 and less than or equal to 25.'; x-amzn-errortype actual 'BadRequestException'.
Cause 4 — list-apis-next-token-whitespace-pattern#task#1, ListApis, 400 vs 400: $.message expected "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\S]+", got "Pagination token exception in operation 'ListApis': invalid payload wrapping schema -23128".
Cause 5 — appsync-create-resolver-sync-conflict-handler-outside-enum#task#5, CreateResolver, 400 vs 400: $.message expected 'SyncConfig can only be specified for a resolver attached to a DynamoDB data source.', got 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.'
Cause 6 — appsync-update-type-name-definition-mismatch#task#4, UpdateType, 400 vs 400: $.message expected 'Type name mismatch between type definition and request.', got "1 validation error detected: Value '9Kettle' at 'typeName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[_A-Za-z][_0-9A-Za-z]*$".

## Steps to Reproduce
Replay the bound wire corpus (trace set simparity-wire-aws-v1) against the emulator; the six steps named under Traces must all pass.
Cause 1: CreateGraphqlApi(name=<valid>, authenticationType='API_KEY', logConfig={fieldLogLevel:'VERBOSE', cloudWatchLogsRoleArn:<arn>}) -> 400 BadRequestException 'The fieldLogLevel is invalid. Please refer to the documentation for more details.'
Cause 2: CreateGraphqlApi with authenticationType='AMAZON_COGNITO_USER_POOLS', then UpdateGraphqlApi(apiId, name, authenticationType='AMAZON_COGNITO_USER_POOLS', userPoolConfig={awsRegion, userPoolId, defaultAction:'PERMIT'}) -> 400 BadRequestException 'Invalid default effect type PERMIT given.'
Cause 3: CreateApi/channel namespaces setup, then GET /v2/apis/{apiId}/channelNamespaces?maxResults=26 -> 400 BadRequestException with the modeled constraint frame naming 'maxResults' and the ceiling 25.
Cause 4: GET /v2/apis?nextToken=<token containing a space> -> 400 BadRequestException with the modeled pattern frame naming 'nextToken' and the unanchored pattern [\\S]+ (no pagination-codec diagnostic).
Cause 5: CreateGraphqlApi, CreateDataSource(type='NONE' or 'AWS_LAMBDA'), then CreateResolver(apiId, typeName, fieldName, dataSourceName=<that non-DynamoDB source>, syncConfig={conflictHandler:..., conflictDetection:'VERSION'}) -> 400 'SyncConfig can only be specified for a resolver attached to a DynamoDB data source.'
Cause 6: CreateGraphqlApi, StartSchemaCreation, then UpdateType(apiId, typeName='9Kettle', format='SDL', definition='type Lamp { id: ID! }') -> 400 'Type name mismatch between type definition and request.' (NOT a typeName pattern violation).
