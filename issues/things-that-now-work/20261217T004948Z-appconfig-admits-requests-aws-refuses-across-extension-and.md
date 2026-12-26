Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-create-extension-action-uri-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-create-extension-action-uri-length-bounds appconfig-create-extension-association-identifier-length-edges appconfig-delete-extension-identifier-length-edge appconfig-get-extension-identifier-length-edge appconfig-list-extension-associations-identifier-length-edges appconfig-update-environment-monitors-bound start-deployment-dynamic-extension-parameter-value-length
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|CreateExtension|4xx->2xx|$.Message
Issue-Key: appconfig|CreateExtension|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appconfig|CreateExtension|4xx->2xx|status
Issue-Key: appconfig|CreateExtensionAssociation|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appconfig|CreateExtensionAssociation|4xx->4xx|status
Issue-Key: appconfig|DeleteExtension|4xx->4xx|$.Message
Issue-Key: appconfig|DeleteExtension|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appconfig|DeleteExtension|4xx->4xx|status
Issue-Key: appconfig|GetExtension|4xx->4xx|$.Message
Issue-Key: appconfig|GetExtension|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appconfig|GetExtension|4xx->4xx|status
Issue-Key: appconfig|ListExtensionAssociations|4xx->2xx|$.Message
Issue-Key: appconfig|ListExtensionAssociations|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appconfig|ListExtensionAssociations|4xx->2xx|status
Issue-Key: appconfig|UpdateEnvironment|4xx->2xx|$.Message
Issue-Key: appconfig|UpdateEnvironment|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appconfig|UpdateEnvironment|4xx->2xx|status
Issue-Key: appconfig|StartDeployment|4xx->2xx|$.Message
Issue-Key: appconfig|StartDeployment|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: appconfig|StartDeployment|4xx->2xx|status
Issue-Related: 20261217T004948Z-appconfig-constraint-messages-substitute-a-count-for-the.md
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig admits requests AWS refuses across extension and monitor validation

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExtension

## Description
Seven net-new root causes where the emulator does not perform a refusal AWS performs: it either accepts the request outright (200/201) or answers a different error class (404 ResourceNotFoundException instead of 400 BadRequestException).

Cause 1 of 7: CreateExtension does not bound an action's Uri.
AWS: Smithy appconfig#Uri is @length 1..2048 and Action$Uri targets it; CreateExtension errors {BadRequestException 400, ConflictException 409, ServiceQuotaExceededException 402}. The recording refuses a 2049+-character action URI with 400 and Message "Extension URI <uri> ..." (fixed lead-in 'Extension URI ' followed by the supplied URI).
Emulator: returns 201 and creates the extension, with no Message and no x-amzn-errortype header.
Why: an over-long action URI is stored and will be dispatched later; the caller never learns the extension is malformed, and a client relying on the 400 to fall back never takes that branch.
Fix: CreateExtension's validation — apply the Uri @length bound to every Action$Uri in ActionsMap.
Traces: appconfig-create-extension-action-uri-length-bounds#task#1.

Cause 2 of 7: CreateExtensionAssociation does not validate ResourceIdentifier as an ARN before resolving the extension.
AWS: ResourceIdentifier targets appconfig#Arn (@length 20..2048, @pattern ^arn:...$); the recording refuses a non-ARN with 400 BadRequestException and the fixed Message 'Supplied ResourceIdentifier is not a valid ARN.'
Emulator: answers 404 ResourceNotFoundException with 'Extension could not be found for account <accountId>.' — it resolves the extension first and never reaches the ARN check.
Why: the caller is told the extension is missing when the real fault is its own ResourceIdentifier, so it retries against an extension that exists; the status class also changes from client-input (400) to not-found (404), which retry policies treat differently.
Fix: CreateExtensionAssociation's validation ordering — validate ResourceIdentifier's ARN shape before the extension lookup.
Traces: appconfig-create-extension-association-identifier-length-edges#task#1 (cluster also covers task#3).

Cause 3 of 7: DeleteExtension does not bound ExtensionIdentifier's name length.
AWS: ExtensionIdentifier targets Identifier (@length 1..2048) but an identifier supplied as a NAME is additionally bounded at 64 (Extension$Name is @length 1..64); the recording refuses with 400 and the fixed Message 'Extension name failed to satisfy constraint: Member must have length less than or equal to 64'.
Emulator: answers 404 ResourceNotFoundException 'Extension could not be found for account <accountId>.'
Why: as Cause 2 — the wrong error class and a message that misattributes the fault to a missing resource.
Fix: DeleteExtension's validation — bound the name-form identifier at 64 before the lookup.
Traces: appconfig-delete-extension-identifier-length-edge#task#1.

Cause 4 of 7: GetExtension, same unvalidated identifier. AWS: 400 with the same fixed Message as Cause 3. Emulator: 404 ResourceNotFoundException. Why: as Cause 3, on the read path. Fix: GetExtension's validation. Traces: appconfig-get-extension-identifier-length-edge#task#1.

Cause 5 of 7: ListExtensionAssociations, same unvalidated identifier, and no refusal at all. AWS: 400 with the same fixed Message as Cause 3 (ExtensionIdentifier is an httpQuery member here). Emulator: answers 200 with a result list — no Message, no x-amzn-errortype. Why: worse than Causes 3-4 — a caller filtering by a malformed extension identifier silently receives a successful, meaningless page instead of a refusal. Fix: ListExtensionAssociations' validation of the extension_identifier query parameter. Traces: appconfig-list-extension-associations-identifier-length-edges#task#1.

Cause 6 of 7: UpdateEnvironment accepts a Monitor with no AlarmRoleArn where AWS requires one.
AWS: recorded behavior — a Monitor submitted without AlarmRoleArn is refused 400 with Message "1 validation error detected: Value null at 'alarmRoleArn' failed to satisfy constraint: Member must not be null." (Smithy marks Monitor$AlarmArn required and Monitor$AlarmRoleArn optional with @length 20..2048 and an IAM-role @pattern, so this required-ness is service-side, beyond the model.)
Emulator: returns 200 and stores the monitor with no role.
Why: the environment ends up with an alarm AppConfig cannot assume a role to read, so a monitored deployment silently loses its rollback trigger; the caller never sees the refusal that would have it supply the role.
Fix: UpdateEnvironment's validation of MonitorList members.
Traces: appconfig-update-environment-monitors-bound#task#13.

Cause 7 of 7: StartDeployment accepts dynamic extension parameters for an action the extension is not associated with.
AWS: recorded behavior — StartDeployment is refused 400 with Message 'The extension <extensionId> is not associated with action <ACTION_POINT>' (fixed text 'The extension ' / ' is not associated with action ', with the extension id from state and the action point from the request). StartDeployment models BadRequestException 400.
Emulator: returns 201 and runs the deployment to completion, no Message and no x-amzn-errortype.
Why: a caller that mistypes an action point, or targets an extension whose association it forgot to create, gets a deployment that looks healthy while the parameters it supplied are dropped on the floor.
Fix: StartDeployment's validation of DynamicExtensionParameters against the environment's extension associations and their action points.
Traces: start-deployment-dynamic-extension-parameter-value-length#task#10.

## Evidence
Cause 1: expected status 400, got 201; $.Message missing (expected 'Extension URI <2049+-char arn-like uri>').
Cause 2: expected status 400, got 404; $.Message expected 'Supplied ResourceIdentifier is not a valid ARN.', got 'Extension could not be found for account <accountId>.'; $headers.x-amzn-errortype got 'ResourceNotFoundException'.
Cause 3: expected status 400, got 404; $.Message expected 'Extension name failed to satisfy constraint: Member must have length less than or equal to 64', got 'Extension could not be found for account <accountId>.'; x-amzn-errortype 'ResourceNotFoundException'.
Cause 4: identical expected/actual pair on GetExtension.
Cause 5: expected status 400, got 200; $.Message and $headers.x-amzn-errortype both absent.
Cause 6: expected status 400, got 200; $.Message missing (expected "1 validation error detected: Value null at 'alarmRoleArn' failed to satisfy constraint: Member must not be null.").
Cause 7: expected status 400, got 201; $.Message missing (expected 'The extension <id> is not associated with action PRE_START_DEPLOYMENT').
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): Uri @length 1..2048; Arn @length 20..2048 @pattern ^arn:...$; Extension$Name @length 1..64; GetExtension/ListExtensionAssociations/CreateExtension/StartDeployment all model BadRequestException httpError 400; Monitor$AlarmArn required, Monitor$AlarmRoleArn targets RoleArn @length 20..2048.
Note: the open issue 20261027T010737Z-appconfig-lambda-backed-extension-action-points-still-never covers extension action points never FIRING; Cause 7 here is the distinct missing refusal when a deployment names an action point the extension is not associated with, and it carries no replay key for this fixture step.

## Steps to Reproduce
1. CreateExtension with an Action whose Uri is 2049+ characters -> accepted 201 (Cause 1).
2. CreateExtensionAssociation with ResourceIdentifier that is not an ARN and an ExtensionIdentifier that exists -> 404 instead of 400 'Supplied ResourceIdentifier is not a valid ARN.' (Cause 2).
3. GetExtension / DeleteExtension with a 65+-character name-form ExtensionIdentifier -> 404 instead of 400 (Causes 3-4); ListExtensionAssociations with the same extension_identifier -> 200 (Cause 5).
4. UpdateEnvironment with Monitors=[{AlarmArn: <arn>}] and no AlarmRoleArn -> 200 instead of 400 (Cause 6).
5. StartDeployment with DynamicExtensionParameters keyed on an action point the environment's extension association does not declare (e.g. PRE_START_DEPLOYMENT) -> 201 instead of 400 (Cause 7).
6. Replay the fixtures named under Traces.
