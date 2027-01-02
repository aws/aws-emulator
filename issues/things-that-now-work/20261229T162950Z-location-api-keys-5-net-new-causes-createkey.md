Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions location.create-key-with-a-taken-name-rejected-and-the-first-key-kept location.create-key-with-an-expire-time-in-the-past-rejected location.create-key-with-both-no-expiry-and-an-expire-time-rejected location.create-key-without-an-expiry-choice-rejected
Issue-Shape-Id: com.amazonaws.location#LocationService
Issue-Key: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions|run#9|AssertionError|assert created["KeyArn"] == expected_arn, (
Issue-Key: location.create-key-with-a-taken-name-rejected-and-the-first-key-kept|run#8|AssertionError|assert (response["Error"]["Code"], response["Error"]["Message"]) == (
Issue-Key: location.create-key-with-an-expire-time-in-the-past-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was accepted: {answered!r}")
Issue-Key: location.create-key-with-both-no-expiry-and-an-expire-time-rejected|_refusal#8|AssertionError|raise AssertionError(f"the call was accepted: {answered!r}")
Issue-Key: location.create-key-without-an-expiry-choice-rejected|_refusal#7|AssertionError|raise AssertionError(f"the call was accepted: {answered!r}")
Issue-Finder-Service: com.amazonaws.location#LocationService
Issue-Trace-Services: com.amazonaws.location#LocationService
Issue-Commit: e94606dc946d6fb803e5904f2ab98121e895f6f7

# location API keys: 5 net-new causes — CreateKey publishes a key/ ARN instead of api-key/, the conflict message is mis-worded, and the ExpireTime/NoExpiry field rules are not enforced at all

> _Note: this issue was identified against the code base at commit `e94606dc946d6fb803e5904f2ab98121e895f6f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKey

## Description
Five net-new root causes in the location crate's API-key surface (CreateKey). All five are the emulator's own behaviour; each must be closed before this issue is submitted.

Cause 1 of 5: CreateKey/DescribeKey publish the API key ARN with the resource type 'key' instead of 'api-key'.
AWS: Smithy: CreateKey POST /metadata/v0/keys (hostPrefix cp.metadata.), output member KeyArn (target Arn, required, @pattern ^arn(:[a-z0-9]+([.-][a-z0-9]+)*){2}(:([a-z0-9]+([.-][a-z0-9]+)*)?){2}:([^/].*)?$). Amazon Location's arnNamespace is 'geo' and an API key resource is identified by the resource type 'api-key', so the ARN AWS answers is arn:<partition>:geo:<region>:<account-id>:api-key/<KeyName> — fixed text 'arn:', the partition, ':geo:', the region the call was made in, the caller's account id, then ':api-key/' and the KeyName taken verbatim from the request. DescribeKey's KeyArn (also required) is the same string.
Emulator: CreateKey answers KeyArn arn:aws:<region>:<account>:key/<KeyName> — correct partition, service, region and account, but the resource type segment is 'key/' rather than 'api-key/'.
Why: the ARN is the key's identity. A client that builds an IAM policy resource, a tag-API resource identifier or a CloudFormation Ref/GetAtt from the returned ARN produces a string that names a resource type AWS does not have, so the resulting policies and cross-service references never match the real key.
Fix: the CreateKey handler's ARN construction in the location service crate (and whatever shared ARN builder DescribeKey/ListKeys read, so every read-back agrees) — the resource-type segment for an API key is 'api-key'.
Traces: location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions.

Cause 2 of 5: the CreateKey duplicate-name ConflictException message is mis-worded.
AWS: Smithy: CreateKey error ConflictException (httpError 409), required member Message (jsonName 'message'). A second CreateKey naming an existing key answers 409 with message 'Api key already exists: <KeyName>.' — fixed text 'Api key already exists: ' (with 'Api' in that exact casing), then the KeyName taken from the request, then a terminating period.
Emulator: 409 ConflictException (status and code are right) with message 'API key already exists: <KeyName>.' — the fixed text is spelled 'API key' instead of 'Api key'.
Why: the status and error code let a client branch correctly, but any client or test that matches or displays the conflict wording sees text the service never emits. This is the same class of defect as open issue 20261029T234705Z-location-refusal-bodies-are-emulator-authored-and-omit (which covers CreateTracker/DescribeTracker/GetDevicePosition/GetMapGlyphs wording) but that issue does not carry CreateKey, so this cause is net-new.
Fix: the CreateKey handler's conflict path in the location service crate.
Traces: location.create-key-with-a-taken-name-rejected-and-the-first-key-kept.

Cause 3 of 5: CreateKey accepts an ExpireTime in the past instead of refusing it.
AWS: Smithy: CreateKeyRequest.ExpireTime (timestamp, date-time, sensitive, optional); error ValidationException (httpError 400) whose required members are Message (jsonName 'message'), Reason (jsonName 'reason', enum ValidationExceptionReason) and FieldList (jsonName 'fieldList', list of {name, message}). An ExpireTime earlier than now is refused 400 ValidationException with message "'ExpireTime' must not be in the past." — entirely fixed text apart from the quoted member name as modelled — Reason 'FieldValidationFailed', and FieldList carrying one entry whose name is the offending member ('ExpireTime') and whose message repeats that same sentence. No key is created, so a subsequent DescribeKey for that name answers 404 ResourceNotFoundException.
Emulator: the call is ACCEPTED — HTTP 200 with a Key value, KeyArn, KeyName and CreateTime — and the key is created.
Why: a client that relies on the service to reject an expiry it already passed silently gets a live-looking key whose state AWS would never have produced; the error path the client codes against is never exercised, and the account accumulates a key the caller believes was rejected.
Fix: CreateKey request validation in the location service crate, ahead of any state mutation, routed through the crate's ValidationException path so Reason and FieldList are populated.
Traces: location.create-key-with-an-expire-time-in-the-past-rejected.

Cause 4 of 5: CreateKey accepts NoExpiry=true together with an ExpireTime instead of refusing the field conflict.
AWS: Smithy: CreateKeyRequest carries both NoExpiry (boolean) and ExpireTime; the ExpireTime documentation states 'One of NoExpiry or ExpireTime must be set', and the two are mutually exclusive. Setting NoExpiry true AND an ExpireTime is refused 400 ValidationException with message "'ExpireTime' must not be set when 'NoExpiry' has value true." — fixed text with the two quoted member names as modelled — Reason 'FieldValidationFailed', FieldList = [{name: 'ExpireTime', message: <the same sentence>}], and no key is created.
Emulator: the call is ACCEPTED — HTTP 200 with Key/KeyArn/KeyName/CreateTime — and the key is created, with no indication which of the two conflicting expiry inputs won.
Why: the caller cannot tell whether the resulting key expires or not; code that depends on the refusal to catch a contradictory configuration proceeds with a key whose expiry semantics are undefined.
Fix: CreateKey request validation in the location service crate — the mutual exclusion of NoExpiry and ExpireTime, checked before state mutation and reported through the ValidationException path.
Traces: location.create-key-with-both-no-expiry-and-an-expire-time-rejected.

Cause 5 of 5: CreateKey accepts a request naming neither ExpireTime nor NoExpiry instead of refusing it as a missing field.
AWS: Smithy: CreateKeyRequest.ExpireTime documentation — 'One of NoExpiry or ExpireTime must be set.' A CreateKey naming neither is refused 400 ValidationException with message "At least one of the following fields must be set: 'ExpireTime', 'NoExpiry'." — fixed text listing the two member names as modelled — Reason 'Missing' (not FieldValidationFailed), FieldList = [{name: 'ExpireTime', message: <the same sentence>}], and no key is created.
Emulator: the call is ACCEPTED — HTTP 200 with Key/KeyArn/KeyName/CreateTime — and a key is created with an unspecified expiry.
Why: the service makes the expiry choice mandatory; the emulator invents a default, so a caller who forgot the field gets a key AWS would have refused and whose expiry behaviour differs between emulator and AWS. The distinct Reason value ('Missing' rather than 'FieldValidationFailed') is also what a client routes on to tell a missing field from an invalid one.
Fix: CreateKey request validation in the location service crate — require exactly one of ExpireTime/NoExpiry, raising ValidationException with Reason 'Missing'.
Traces: location.create-key-without-an-expiry-choice-rejected.

## Evidence
Cause 1 — location.create-key-publishes-an-api-key-arn-and-describe-key-returns-its-restrictions: CreateKey answered KeyArn 'arn:aws:geo:<region>:<account>:key/<KeyName>'; expected 'arn:aws:geo:<region>:<account>:api-key/<KeyName>' (the check compared against the region it called and the account STS GetCallerIdentity reported; only the resource-type segment differs).

Cause 2 — location.create-key-with-a-taken-name-rejected-and-the-first-key-kept: HTTP 409 and Code 'ConflictException' match; Message was 'API key already exists: <KeyName>.', expected 'Api key already exists: <KeyName>.'.

Cause 3 — location.create-key-with-an-expire-time-in-the-past-rejected: CreateKey(KeyName=<name>, Restrictions=..., ExpireTime=now-1d) returned HTTP 200 {'Key': <secret>, 'KeyArn': ..., 'KeyName': <name>, 'CreateTime': ...} instead of raising. Expected HTTP 400, Code 'ValidationException', Message "'ExpireTime' must not be in the past.", Reason 'FieldValidationFailed', FieldList [{'Name': 'ExpireTime', 'Message': "'ExpireTime' must not be in the past."}], and DescribeKey(<name>) then answering 404 ResourceNotFoundException 'Api key not found: <name>.'.

Cause 4 — location.create-key-with-both-no-expiry-and-an-expire-time-rejected: CreateKey(KeyName=<name>, Restrictions=..., NoExpiry=True, ExpireTime=now+1d) returned HTTP 200 with Key/KeyArn/KeyName/CreateTime instead of raising. Expected HTTP 400, Code 'ValidationException', Message "'ExpireTime' must not be set when 'NoExpiry' has value true.", Reason 'FieldValidationFailed', FieldList [{'Name': 'ExpireTime', 'Message': <same sentence>}], no key created.

Cause 5 — location.create-key-without-an-expiry-choice-rejected: CreateKey(KeyName=<name>, Restrictions=...) with neither ExpireTime nor NoExpiry returned HTTP 200 with Key/KeyArn/KeyName/CreateTime instead of raising. Expected HTTP 400, Code 'ValidationException', Message "At least one of the following fields must be set: 'ExpireTime', 'NoExpiry'.", Reason 'Missing', FieldList [{'Name': 'ExpireTime', 'Message': <same sentence>}], no key created.

In causes 3-5 the control CreateKey in the same check (a valid NoExpiry=true, or a valid future ExpireTime) was accepted, so the operation itself is reachable — only the field-pair validation is absent.

## Steps to Reproduce
1. Build and boot the emulator and point a botocore 'location' client at it.
2. Cause 1: create_key(KeyName=<unique>, Restrictions={'AllowActions': ['geo-maps:GetTile'], 'AllowResources': ['arn:aws:geo-maps:<region>::provider/default']}, NoExpiry=True) and read KeyArn — observe the ':key/' resource segment where AWS answers ':api-key/'. describe_key(KeyName=<unique>) returns the same wrong ARN.
3. Cause 2: call create_key again with the SAME KeyName and different restrictions; catch the ClientError and compare Error.Message with 'Api key already exists: <KeyName>.'.
4. Cause 3: create_key(KeyName=<fresh>, Restrictions=..., ExpireTime=datetime.now(timezone.utc) - timedelta(days=1)) — observe HTTP 200 instead of a 400 ValidationException; describe_key(<fresh>) then finds a key AWS would never have created.
5. Cause 4: create_key(KeyName=<fresh>, Restrictions=..., NoExpiry=True, ExpireTime=datetime.now(timezone.utc) + timedelta(days=1)) — observe HTTP 200 instead of the 400 field-conflict refusal.
6. Cause 5: create_key(KeyName=<fresh>, Restrictions=...) with neither ExpireTime nor NoExpiry — observe HTTP 200 instead of the 400 'Missing' refusal.
7. Re-replay the behavioral checks listed in trace_ids to confirm all five causes are closed.
