Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: resiliencehub.alarm-recommendations-target-the-assessed-resources resiliencehub.recommendation-template-delete-unlists-and-frees-its-name resiliencehub.arn-identified-resource-reports-arn-type resiliencehub.app-client-token-over-maximum-length-rejected resiliencehub.import-resources-unknown-strategy-rejected resiliencehub.delete-app-version-resource-same-token-repeat-rejected resiliencehub.create-app-token-reused-for-other-name-rejected
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub.alarm-recommendations-target-the-assessed-resources|_until#22|AssertionError|raise AssertionError(f"{what} had not settled when the budget ran out: {value!r}")
Issue-Key: resiliencehub.recommendation-template-delete-unlists-and-frees-its-name|_until#17|AssertionError|raise AssertionError(f"{what} had not settled when the budget ran out: {value!r}")
Issue-Key: resiliencehub.arn-identified-resource-reports-arn-type|run#19|AssertionError|assert by_arn == {"identifier": topic_arn, "type": "Arn"}, (
Issue-Key: resiliencehub.app-client-token-over-maximum-length-rejected|run#8|AssertionError|assert (code, message) in (
Issue-Key: resiliencehub.import-resources-unknown-strategy-rejected|run#15|AssertionError|assert got == want, f"importStrategy 'Merge' was answered {got!r}, expected {want!r}"
Issue-Key: resiliencehub.delete-app-version-resource-same-token-repeat-rejected|run#18|AssertionError|assert replay == missing, f"the same-token repeat gave {replay!r}, expected {missing!r}"
Issue-Key: resiliencehub.create-app-token-reused-for-other-name-rejected|run#18|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351

# resiliencehub: draft resolution never leaves Pending, ARN-typed physicalResourceId carries account/Region, and three refusal messages use non-AWS wording

> _Note: this issue was identified against the code base at commit `d40ae71eda3c1f7ccaa5a4ce82c886c6bf6b6351`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResolveAppVersionResources

## Description
Five distinct root causes in the Resilience Hub emulator, all found by replaying the behavioral suite (15/33 passed). None is blocked by an unimplemented scaffold stub and none is owned by an open issue: the only open resiliencehub-family issues are 20261228T123550Z-resiliencehub-404-resourcenotfoundexception-bodies-still-serialize-type-as (the restJson1 `__type` body discriminator) and 20261113T163326Z-resiliencehubv2-tagresource-empty-response-omits-the-content-length (a different service); neither carries any of the replay keys below. A fixer must close ALL FIVE causes below before submitting.

Cause 1 of 5: a draft's resource resolution never completes — DescribeAppVersionResourcesResolutionStatus answers 'Pending' forever.
  AWS: Smithy: ResolveAppVersionResources (restJson1, POST /resolve-app-version-resources, 200) returns resolutionId (String255, required) and status (ResourceResolutionStatusType, required); DescribeAppVersionResourcesResolutionStatus (POST /describe-app-version-resources-resolution-status, 200) returns the same status enum, whose values are Pending, InProgress, Failed, Success. On AWS a resolution started for a draft that holds valid mappings advances through Pending/InProgress to a terminal Success (or Failed, with errorMessage set) within seconds, and only then do ListAppVersionResources / PublishAppVersion / StartAppAssessment see a resolved draft. A status that never becomes terminal is not a state AWS leaves a resolution in.
  Emulator: ResolveAppVersionResources mints a resolutionId, but every subsequent DescribeAppVersionResourcesResolutionStatus for that resolutionId keeps answering status 'Pending'. Both checks poll until their time budget is exhausted and fail with "the draft's resolution had not settled when the budget ran out: 'Pending'".
  Why: every client that waits for a resolution to settle before publishing a version, listing resolved resources or starting an assessment hangs forever against the emulator; an entire downstream of the service (publish -> assess -> recommendations -> templates) is unreachable, so no caller can get past the resolve step.
  Fix: the ResolveAppVersionResources handler and the resolution state it writes — the resolution record must be driven to a terminal status (Success when the draft's mappings resolve, Failed + errorMessage otherwise) so the describe handler reads back a terminal value, rather than being parked at the initial Pending.
  Traces: resiliencehub.alarm-recommendations-target-the-assessed-resources, resiliencehub.recommendation-template-delete-unlists-and-frees-its-name.

Cause 2 of 5: a resource added by its ARN reports a physicalResourceId carrying awsRegion and awsAccountId.
  AWS: Smithy: PhysicalResourceId has required members identifier (String255) and type (PhysicalIdentifierType, values Arn/Native) plus OPTIONAL awsRegion and awsAccountId. The model documents type=Arn as the form used for AWS::SNS::Topic (among others), and the service itself refuses an Arn-typed mapping that carries an account: CreateAppVersionResource with an ARN physicalResourceId plus awsAccountId is answered ValidationException "Property: accountId is not supported for resource identifier type: Arn". So an ARN-identified resource is reported with identifier and type only — the Region and account are carried by the ARN itself and are not echoed as separate members.
  Emulator: CreateAppVersionResource with resourceType AWS::SNS::Topic and an SNS topic ARN as physicalResourceId (no awsRegion/awsAccountId in the request) answers physicalResource.physicalResourceId = {identifier: <topic arn>, type: 'Arn', awsRegion: <region>, awsAccountId: <account>} — it injects the caller's Region and account into an Arn-typed identifier. (The fixed part of the requirement is the member set; the ARN, Region and account values are per-request.)
  Why: a client that round-trips a mapping — reads a resource and sends it back, or compares the created mapping against the resolved listing — gets a body AWS would never emit, and one the service's own validation rejects when resubmitted (accountId is not supported for identifier type Arn), so read-modify-write of an app's resource map breaks.
  Fix: the CreateAppVersionResource handler's physicalResourceId construction (and the shared PhysicalResourceId serialization used by DescribeAppVersionResource / ListAppVersionResources) must leave awsRegion and awsAccountId unset when the identifier type is Arn, and set them only for Native identifiers.
  Traces: resiliencehub.arn-identified-resource-reports-arn-type.

Cause 3 of 5: ValidationException for a string constraint violation is worded in the generic "N validation errors detected" style instead of Resilience Hub's bracketed JSON-schema style.
  AWS: Smithy: CreateApp.clientToken targets ClientToken with @length 1..63 and @pattern ^[A-Za-z0-9_.-]{0,63}$; the modeled refusal is ValidationException (client, httpError 400, message String500). Recorded behavior for the wording: Resilience Hub renders constraint failures as a single bracketed list of the violated constraints, e.g. `[string "<value>" is too long (length: <actual>, maximum allowed: <max>), ECMA 262 regex "<pattern>" does not match input string "<value>"]`, the two clauses in either order. Fixed text is `[string "` / `" is too long (length: ` / `, maximum allowed: ` / `)` and `ECMA 262 regex "` / `" does not match input string "`; the value, its actual length, the maximum and the pattern are taken from the request and the model.
  Emulator: answers ValidationException with "2 validation errors detected: Value '<token>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 63; Value '<token>' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9_.-]{0,63}$" — the AWS-Query/EC2-style message, not Resilience Hub's.
  Why: the error code and 400 status are right but the message is a requirement too; a client (or a test, or an operator reading logs) that matches on Resilience Hub's documented wording does not recognise the refusal, and tooling that parses the bracketed clause list to report which constraint failed gets nothing it can parse.
  Fix: the input-validation layer this service renders refusals through — ValidationException messages for @length/@pattern violations must be rendered in the bracketed form above, not the generic "N validation errors detected" template.
  Traces: resiliencehub.app-client-token-over-maximum-length-rejected.

Cause 4 of 5: ValidationException for an unknown enum value is likewise worded in the generic style.
  AWS: Smithy: ImportResourcesToDraftAppVersion.importStrategy targets ResourceImportStrategyType, an enum whose only values are AddOnly and ReplaceAll; the modeled refusal is ValidationException (client, 400). Recorded behavior for the wording: Resilience Hub answers `[instance value ("<value>") not found in enum (possible values: ["AddOnly","ReplaceAll"])]` — fixed text `[instance value ("` / `") not found in enum (possible values: [` / `])]`, with the rejected value from the request and the quoted, comma-separated value list from the model.
  Emulator: answers ValidationException "1 validation error detected: Value 'Merge' at 'importStrategy' failed to satisfy constraint: Member must satisfy enum value set: [AddOnly, ReplaceAll]".
  Why: same consequence as cause 3, on the enum class of refusal: the message a client sees is not the message AWS serves, so wording-sensitive clients and tests diverge. It is listed separately because it is a second message template in the validation layer and will not be closed by fixing the length/pattern renderer alone.
  Fix: the same input-validation layer's enum-violation message template (ImportResourcesToDraftAppVersion's validation path).
  Traces: resiliencehub.import-resources-unknown-strategy-rejected.

Cause 5 of 5: the ResourceNotFoundException for a missing app-version resource uses an invented message instead of AWS's.
  AWS: Smithy: DeleteAppVersionResource and DescribeAppVersionResource both model ResourceNotFoundException (client, httpError 404, members message/resourceId/resourceType). Recorded behavior: when the named resource is not in the application's draft, Resilience Hub answers code ResourceNotFoundException with the constant message "Resource not found in application" — the whole message is fixed text; it embeds no appArn, appVersion or resourceName.
  Emulator: answers ResourceNotFoundException with "App version draft of appArn <appArn> holds no such resource" — different fixed text, and it interpolates the appArn, which AWS's message for this class does not.
  Why: a client distinguishing "the application is gone" from "this resource is gone" by message text, and any retry/idempotency logic keyed on that constant string, misbehaves; the repeat of a delete with the same clientToken (AWS refuses it as a missing resource) and the read-after-delete both answer text no AWS client expects.
  Fix: the DeleteAppVersionResource and DescribeAppVersionResource handlers' not-found path (and the shared helper that builds this message in the service's state module) must emit the constant "Resource not found in application" for a resource missing from an app version.
  Traces: resiliencehub.delete-app-version-resource-same-token-repeat-rejected.

Cause 6 of 5 (none) — five causes total.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1): resiliencehub 15/33 passed (45%), 18 failed. Eleven of the failures are marked ALREADY FILED (blocked by unimplemented scaffold stubs PutDraftAppVersionTemplate, ListAlarmRecommendations, ListResiliencyPolicies, ImportResourcesToDraftAppVersion, UpdateAppVersionResource, ListAppVersionAppComponents) and are NOT part of this issue. The seven remaining failures cluster into the five causes above:

Cause 1 — [mismatch] resiliencehub.alarm-recommendations-target-the-assessed-resources
  AssertionError: the draft's resolution had not settled when the budget ran out: 'Pending'
  (check line 170: polls describe_app_version_resources_resolution_status until status in ("Success","Failed"))
  [mismatch] resiliencehub.recommendation-template-delete-unlists-and-frees-its-name
  AssertionError: the draft's resolution had not settled when the budget ran out: 'Pending' (same poll, line 152)

Cause 2 — [mismatch] resiliencehub.arn-identified-resource-reports-arn-type
  expected: physicalResourceId == {'identifier': <topicArn>, 'type': 'Arn'}
  actual:   {'awsAccountId': '000000000000', 'awsRegion': 'us-west-2', 'identifier': 'arn:aws:sns:us-west-2:000000000000:sim2real-rh-idtype-t-<id>', 'type': 'Arn'}
  (request sent NO awsRegion/awsAccountId; the same check shows the service refuses an Arn identifier carrying awsAccountId with ValidationException "Property: accountId is not supported for resource identifier type: Arn")

Cause 3 — [mismatch] resiliencehub.app-client-token-over-maximum-length-rejected
  expected: ('ValidationException', '[string "<64-char token>" is too long (length: 64, maximum allowed: 63), ECMA 262 regex "^[A-Za-z0-9_.-]{0,63}$" does not match input string "<64-char token>"]') — either clause order
  actual:   ('ValidationException', "2 validation errors detected: Value '<64-char token>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 63; Value '<64-char token>' at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9_.-]{0,63}$")

Cause 4 — [mismatch] resiliencehub.import-resources-unknown-strategy-rejected
  expected: ('ValidationException', '[instance value ("Merge") not found in enum (possible values: ["AddOnly","ReplaceAll"])]')
  actual:   ('ValidationException', "1 validation error detected: Value 'Merge' at 'importStrategy' failed to satisfy constraint: Member must satisfy enum value set: [AddOnly, ReplaceAll]")

Cause 5 — [mismatch] resiliencehub.delete-app-version-resource-same-token-repeat-rejected
  expected: ('ResourceNotFoundException', 'Resource not found in application')
  actual:   ('ResourceNotFoundException', 'App version draft of appArn arn:aws:resiliencehub:us-west-2:000000000000:app/<uuid> holds no such resource')

Model citations used (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json):
  ResourceResolutionStatusType = enum [Pending, InProgress, Failed, Success]; ResolveAppVersionResources/DescribeAppVersionResourcesResolutionStatus both return it as required.
  PhysicalResourceId = {identifier (required, String255), type (required, PhysicalIdentifierType: Arn|Native), awsRegion (optional), awsAccountId (optional)}.
  CreateApp.clientToken = ClientToken, @length 1..63, @pattern ^[A-Za-z0-9_.-]{0,63}$; ValidationException client/400, message String500.
  ResourceImportStrategyType = enum [AddOnly, ReplaceAll].
  DeleteAppVersionResource / DescribeAppVersionResource both model ResourceNotFoundException client/404.

## Steps to Reproduce
Boot the emulator from this checkout and run the resiliencehub behavioral checks listed in trace_ids. Per cause:

Cause 1: CreateApp; CreateAppVersionResource twice (an S3 bucket by name and an SNS topic by ARN); POST /resolve-app-version-resources with appVersion=draft; then poll POST /describe-app-version-resources-resolution-status with the returned resolutionId. Observe status stays 'Pending' indefinitely instead of reaching 'Success'.

Cause 2: CreateApp, then POST /create-app-version-resource with resourceType=AWS::SNS::Topic, physicalResourceId=<an SNS topic ARN>, logicalResourceId={identifier:'alerts'}, resourceName='alerts' and NO awsRegion/awsAccountId. Inspect physicalResource.physicalResourceId: it contains awsRegion and awsAccountId in addition to identifier/type='Arn'.

Cause 3: POST /create-app with a 64-character clientToken matching ^[A-Za-z0-9_.-]*$ (one over the 63 maximum). Observe HTTP 400 ValidationException with the "2 validation errors detected: ..." message instead of the bracketed "[string \"...\" is too long (length: 64, maximum allowed: 63), ECMA 262 regex ... ]" message.

Cause 4: POST /import-resources-to-draft-app-version with importStrategy='Merge'. Observe HTTP 400 ValidationException with "1 validation error detected: ... Member must satisfy enum value set: [AddOnly, ReplaceAll]" instead of '[instance value ("Merge") not found in enum (possible values: ["AddOnly","ReplaceAll"])]'.

Cause 5: CreateApp; CreateAppVersionAppComponent; CreateAppVersionResource for a resource; DeleteAppVersionResource for it with clientToken T (succeeds); repeat the same DeleteAppVersionResource with the same clientToken T. Observe HTTP 404 ResourceNotFoundException whose message is "App version draft of appArn <arn> holds no such resource" instead of the constant "Resource not found in application". The same wrong message is served by DescribeAppVersionResource for the deleted resource.
