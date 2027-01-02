Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resiliencehub.alarm-recommendations-target-the-assessed-resources resiliencehub.recommendation-template-delete-unlists-and-frees-its-name resiliencehub.arn-identified-resource-reports-arn-type resiliencehub.create-app-token-reused-for-other-name-rejected resiliencehub.resource-naming-unknown-component-adds-it-to-draft
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub.alarm-recommendations-target-the-assessed-resources|_until#30|AssertionError|raise AssertionError(f"{what} had not settled when the budget ran out: {value!r}")
Issue-Key: resiliencehub.recommendation-template-delete-unlists-and-frees-its-name|_until#23|AssertionError|raise AssertionError(f"{what} had not settled when the budget ran out: {value!r}")
Issue-Key: resiliencehub.arn-identified-resource-reports-arn-type|run#26|AssertionError|assert got == (
Issue-Key: resiliencehub.create-app-token-reused-for-other-name-rejected|run#20|AssertionError|assert taken == ("ConflictException", "Resource with provided properties already exists"), (
Issue-Key: resiliencehub.resource-naming-unknown-component-adds-it-to-draft|run#23|AssertionError|assert listed["type"] == "AWS::ResilienceHub::StorageAppComponent", (
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: e41334373dd0bb9b0c87cdb51ce0e323ff3976cb

# resiliencehub: 4 net-new causes — an assessment never leaves Pending, ARN-only resource types mis-refused, duplicate app name ConflictException reworded, and auto-created app components are always typed AppCommon

> _Note: this issue was identified against the code base at commit `e41334373dd0bb9b0c87cdb51ce0e323ff3976cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAppAssessment

## Description
Four distinct root causes in the Resilience Hub emulator, all grounded in the behavioral replay of this checkout (resiliencehub 18/33 passed). None of the five failing checks below is marked ALREADY FILED (the other ten failures are blocked by the unimplemented scaffold stubs ListAppVersionResourceMappings, DescribeDraftAppVersionResourcesImportStatus, ListAlarmRecommendations, ListResiliencyPolicies, ImportResourcesToDraftAppVersion and UpdateAppVersionResource, which have their own issues) and none is OWNED by an open issue. The nearest resolved issue, 20261229T125326Z-resiliencehub-draft-resolution-never-leaves-pending-arn-typed, shares three of these check ids but closed EARLIER assertions in them (the draft RESOLUTION status, the Arn-typed physicalResourceId member set, the clientToken/enum/not-found wordings); every cause below is a later assertion in the same checks, i.e. net-new, and none of them is a refusal of a call that AWS answers 2xx, so none REOPENS it. A fixer must close ALL FOUR causes before submitting.

Cause 1 of 4: an application assessment never reaches a terminal AssessmentStatus — DescribeAppAssessment keeps answering 'Pending' for the whole of a client's polling window.
  AWS: Smithy: StartAppAssessment (restJson1, POST /start-app-assessment, 200) returns assessment (AppAssessment, required); DescribeAppAssessment (POST /describe-app-assessment, 200) returns the same structure, whose assessmentStatus (AssessmentStatus, required) has values Pending, InProgress, Failed, Success, and whose endTime, compliance, complianceStatus, resiliencyScore, cost and driftStatus are the members a FINISHED assessment reports. On AWS an assessment started against a published (release) version advances out of Pending to a terminal Success (or Failed with message set) on its own, and only then are ListAlarmRecommendations, CreateRecommendationTemplate and the compliance rollup reachable; Pending is not a state AWS parks an assessment in.
  Emulator: after CreateApp + two CreateAppVersionResource + ResolveAppVersionResources (which now does settle Success) + PublishAppVersion + StartAppAssessment, the checks poll DescribeAppAssessment every 2 s and it keeps answering assessmentStatus 'Pending' with driftStatus 'NotChecked' and no endTime/compliance/complianceStatus/resiliencyScore/cost, until each check's time budget is exhausted: "the assessment had not settled when the budget ran out: {... 'assessmentStatus': 'Pending', 'driftStatus': 'NotChecked' ...}". Hypothesis: the completion gate — AppAssessmentRecord::completes_at = now + ASSESSMENT_SPAN, read back by AppAssessmentRecord::assessment_at(now) which downgrades everything while now < completes_at — is never observed to have elapsed by any read this emulator serves, exactly the condition the sibling resolution path was given RESOLUTION_SPAN = 1 ms to avoid.
  Why: every client that waits for an assessment to finish before reading its score, its compliance or its alarm/template recommendations hangs forever against the emulator, and the whole assess -> recommend -> template downstream of the service is unreachable.
  Fix: the StartAppAssessment handler and the assessment state it writes (the AppAssessmentRecord completion gate in the service's state module, and the ASSESSMENT_SPAN it is derived from) — the record must become terminal where a polling client can observe it, as the resolution record already does, rather than staying permanently non-terminal.
  Traces: resiliencehub.alarm-recommendations-target-the-assessed-resources, resiliencehub.recommendation-template-delete-unlists-and-frees-its-name.

Cause 2 of 4: CreateAppVersionResource does not refuse a NATIVE identifier for an ARN-only resource type; it falls through to its resource-existence check and words the refusal as a missing resource.
  AWS: Smithy: CreateAppVersionResource.physicalResourceId (String2048, required, 1..2048) is stored as PhysicalResourceId whose type is PhysicalIdentifierType (Arn|Native); the modeled refusal is ValidationException (client, httpError 400, message String500). Recorded behavior: a resource type Resilience Hub only accepts by ARN (AWS::SNS::Topic) named by a non-ARN identifier is refused 400 ValidationException with the message "Invalid resource identifier. Expected arn but received native. resource type: <resourceType>, nativeIdentifier: <physicalResourceId>". Fixed text: "Invalid resource identifier. Expected arn but received native. resource type: " and ", nativeIdentifier: "; the resource type and the identifier are the values the request carried.
  Emulator: the same call is answered 400 ValidationException "Invalid resource mapping. The given resource does not exist. Resource Type: <resourceType>, Resource Id: <physicalResourceId>" — the absent-resource message, because the handler runs its identifier-type checks only for the Arn case (the accountId-beside-an-ARN refusal) and then asks the owning service whether the named resource exists, so the identifier-TYPE violation is never reported.
  Why: the error code and status are right but the message is a requirement too: a client told "the given resource does not exist" goes looking for a topic to create, when the actual fault is that it must pass the topic's ARN rather than its name; it is a non-retryable request-shape error reported as a missing-dependency error.
  Fix: the CreateAppVersionResource handler's validation, before the resource-existence callback — for a resource type this service accepts only by ARN, a Native identifier must be refused with the identifier-type ValidationException above.
  Traces: resiliencehub.arn-identified-resource-reports-arn-type.

Cause 3 of 4: the duplicate-app-name ConflictException is worded by the emulator and interpolates the name, where AWS serves a constant message.
  AWS: Smithy: CreateApp.name (EntityName, required, pattern ^[A-Za-z0-9][A-Za-z0-9_\-]{1,59}$) with modeled ConflictException (client, httpError 409, members message/resourceId/resourceType). Recorded behavior: CreateApp carrying a FRESH clientToken for a name an application of this account already answers to is refused 409 ConflictException with the message "Resource with provided properties already exists" — the entire message is fixed text and embeds no app name or ARN (unlike the same-token-different-body conflict, which does name the token and which the emulator already words correctly).
  Emulator: answers ConflictException "App with name <name> already exists." — different fixed text plus the requested name interpolated (state module, duplicate_app_name_message).
  Why: clients and tooling that branch on the conflict text cannot tell "this name is taken" from any other 409, and anything matching AWS's constant string does not recognise the refusal; the message is part of the contract even though the code and status are right.
  Fix: the CreateApp handler's name-conflict path and the shared duplicate-app-name message builder in the service's state module.
  Traces: resiliencehub.create-app-token-reused-for-other-name-rejected.

Cause 4 of 4: an Application Component that CreateAppVersionResource creates because the request named one the draft does not hold is always typed AWS::ResilienceHub::AppCommonAppComponent, whatever the resource's tier.
  AWS: Smithy: CreateAppVersionResource.appComponents (AppComponentNameList, required) is documented "If an Application Component is not part of the Resilience Hub application, it will be added"; AppComponent.type (String255, required) carries the Resilience Hub component type. Recorded behavior: a component created this way for an AWS::S3::Bucket resource is listed by ListAppVersionAppComponents and read by DescribeAppVersionAppComponent with type "AWS::ResilienceHub::StorageAppComponent" — the storage tier the resource's type belongs to — with id and name both the name the request used. AppCommonAppComponent is the application-wide component the service maintains itself (id/name "appcommon"), not the type it gives a component created for a tiered resource.
  Emulator: the handler mints the component with the constant CREATED_APP_COMPONENT_TYPE = "AWS::ResilienceHub::AppCommonAppComponent", so the draft lists the created component as type 'AWS::ResilienceHub::AppCommonAppComponent' instead of the storage type the bucket belongs to (check: "the created component has type 'AWS::ResilienceHub::AppCommonAppComponent', expected the storage component type an S3 bucket belongs to").
  Why: the component type is what Resilience Hub groups and assesses by; a client that reads back the component it just created (or filters components by tier to attach further resources or to interpret recommendations) sees every implicitly created component collapsed into the application-wide type, which also collides conceptually with the real appcommon component.
  Fix: the CreateAppVersionResource handler's component-creation branch — the created AppComponent.type must be derived from the resource's resourceType tier (storage for AWS::S3::Bucket, and likewise for the compute/database/networking/message-queue tiers the service publishes) instead of the single AppCommon constant.
  Traces: resiliencehub.resource-naming-unknown-component-adds-it-to-draft.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against this checkout: resiliencehub 18/33 passed (55%), 15 failed; 10 of the failures are marked ALREADY FILED (unimplemented scaffold stubs ListAppVersionResourceMappings, DescribeDraftAppVersionResourcesImportStatus, ListAlarmRecommendations, ListResiliencyPolicies, ImportResourcesToDraftAppVersion, UpdateAppVersionResource) and are NOT part of this issue. The five remaining failures cluster into the four causes above.

Cause 1 — [mismatch] resiliencehub.alarm-recommendations-target-the-assessed-resources
  AssertionError: the assessment had not settled when the budget ran out: {'appArn': 'arn:aws:resiliencehub:<region>:<account>:app/<uuid>', 'appVersion': '1', 'assessmentArn': 'arn:aws:resiliencehub:<region>:<account>:app-assessment/<uuid>', 'assessmentName': '<name>', 'assessmentStatus': 'Pending', 'driftStatus': 'NotChecked', 'invoker': 'User', 'policy': {...}, 'startTime': <ts>, 'tags': {...}, 'versionName': 'Version-1'}
  (check line 209: polls describe_app_assessment until assessmentStatus in ("Success","Failed") — the preceding resolution poll at line 192 now settles Success, so the draft-resolution cause of 20261229T125326Z is closed and this is the NEXT wait)
  [mismatch] resiliencehub.recommendation-template-delete-unlists-and-frees-its-name
  AssertionError: the assessment had not settled when the budget ran out: {... 'assessmentStatus': 'Pending', 'driftStatus': 'NotChecked' ...} (same poll, check line 165)
  Expected members of a finished assessment (endTime, compliance, complianceStatus, resiliencyScore, cost) are all absent, which is exactly AppAssessmentRecord::assessment_at's pre-completion projection.
  Code: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:169 (ASSESSMENT_SPAN = 3 s), :476 (completes_at), :498-510 (assessment_at downgrades while now < completes_at); services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/start_app_assessment.rs:324 (AppAssessmentRecord::started_at); src/ops/describe_app_assessment.rs:163-170 (reads assessment_at(SystemTime::now())). Compare src/state.rs:161, RESOLUTION_SPAN = 1 ms, whose doc states the first status read after a resolve already reports a terminal status.

Cause 2 — [mismatch] resiliencehub.arn-identified-resource-reports-arn-type (check line 442)
  expected: ('ValidationException', 'Invalid resource identifier. Expected arn but received native. resource type: AWS::SNS::Topic, nativeIdentifier: <non-arn identifier>')
  actual:   ('ValidationException', 'Invalid resource mapping. The given resource does not exist. Resource Type: AWS::SNS::Topic, Resource Id: <non-arn identifier>')
  (request: POST /create-app-version-resource, resourceType=AWS::SNS::Topic, physicalResourceId=<a plain name>, logicalResourceId={identifier:'byname'}, resourceName='byname'. The earlier assertions of this check — Arn-typed physicalResourceId member set, Native identifier with region/account, the accountId-beside-an-ARN refusal — now pass.)
  Code: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/create_app_version_resource.rs:234-241 (identifier-type check covers only the Arn+accountId case) and :285-299 (falls through to mapped_resources::physical_resource_is_absent and state::absent_resource_mapping_message).

Cause 3 — [mismatch] resiliencehub.create-app-token-reused-for-other-name-rejected (check line 583)
  expected: ('ConflictException', 'Resource with provided properties already exists')
  actual:   ('ConflictException', 'App with name <requested name> already exists.')
  (request: POST /create-app with an existing name and a FRESH clientToken; the same check's same-token-different-name conflict at line 574, 'Got two different request with the same token: <token>, please use a different token', passes.)
  Code: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:2323-2325 (duplicate_app_name_message).

Cause 4 — [mismatch] resiliencehub.resource-naming-unknown-component-adds-it-to-draft (check line 139)
  AssertionError: the created component has type 'AWS::ResilienceHub::AppCommonAppComponent', expected the storage component type an S3 bucket belongs to ('AWS::ResilienceHub::StorageAppComponent')
  (request: POST /create-app-version-resource with resourceType=AWS::S3::Bucket and appComponents=[<a name the draft does not hold>]; the component IS created and is addressable by its name, only its type diverges.)
  Code: services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/create_app_version_resource.rs:421-435 and :491 (const CREATED_APP_COMPONENT_TYPE = "AWS::ResilienceHub::AppCommonAppComponent"); services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/state.rs:88-109 (appcommon is the service's own application-wide component) and :1912-1945 (the per-tier type namespace).

Model citations (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json):
  AssessmentStatus = enum [Pending, InProgress, Failed, Success]; AppAssessment$assessmentStatus required; endTime/compliance/complianceStatus/resiliencyScore/cost/driftStatus optional.
  StartAppAssessment / DescribeAppAssessment: POST /start-app-assessment, /describe-app-assessment, 200, both returning AppAssessment.
  CreateAppVersionResource: physicalResourceId String2048 required; appComponents AppComponentNameList required; errors include ValidationException (400) and ConflictException (409). PhysicalIdentifierType = enum [Arn, Native].
  AppComponent = {name (EntityName255, required), type (String255, required), id (EntityName255), additionalInfo}.
  CreateApp: name EntityName required; ConflictException client/409 with message String500.

## Steps to Reproduce
Boot the emulator from this checkout and run the five resiliencehub behavioral checks listed in trace_ids. Per cause:

Cause 1: CreateResiliencyPolicy; CreateApp with that policyArn; CreateAppVersionResource for an S3 bucket (by name) and an SNS topic (by ARN); ResolveAppVersionResources on appVersion=draft and poll DescribeAppVersionResourcesResolutionStatus to Success; PublishAppVersion; StartAppAssessment with appVersion='release'; then poll POST /describe-app-assessment with the returned assessmentArn. Observe assessmentStatus stays 'Pending' (driftStatus 'NotChecked', no endTime/compliance/resiliencyScore/cost) for the whole polling window instead of reaching 'Success'.

Cause 2: CreateApp, then POST /create-app-version-resource with resourceType='AWS::SNS::Topic' and physicalResourceId set to a plain name (not an ARN), logicalResourceId={identifier:'byname'}, resourceName='byname'. Observe HTTP 400 ValidationException 'Invalid resource mapping. The given resource does not exist. Resource Type: AWS::SNS::Topic, Resource Id: <name>' instead of 'Invalid resource identifier. Expected arn but received native. resource type: AWS::SNS::Topic, nativeIdentifier: <name>'.

Cause 3: POST /create-app with name N and clientToken T (succeeds), then POST /create-app with the SAME name N and a DIFFERENT clientToken. Observe HTTP 409 ConflictException 'App with name N already exists.' instead of the constant 'Resource with provided properties already exists'.

Cause 4: Create an S3 bucket; CreateApp; POST /create-app-version-resource with resourceType='AWS::S3::Bucket', physicalResourceId=<bucket>, appComponents=['<a component name the draft does not hold>'], awsRegion/awsAccountId set. Then ListAppVersionAppComponents (appVersion='draft') and DescribeAppVersionAppComponent by that id. Observe type 'AWS::ResilienceHub::AppCommonAppComponent' instead of 'AWS::ResilienceHub::StorageAppComponent'.
