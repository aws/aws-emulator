Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__s3.obs-s3-2-arn-prefix-exclusion-withholds-object-data-events
Issue-Key: cloudtrail__s3.obs-s3-2-arn-prefix-exclusion-withholds-object-data-events|run#26|Timeout|time.sleep(_POLL_INTERVAL_S)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.s3#AmazonS3
Issue-Commit: 5c08733755d7b531b14958e89f03578d324f335b

# cloudtrail__s3: a logging trail with an AWS::S3::Object advanced event selector still yields no observable S3 object data-event log file, so the resources.ARN StartsWith/NotStartsWith exclusion cannot be graded

> _Note: this issue was identified against the code base at commit `5c08733755d7b531b14958e89f03578d324f335b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartLogging

## Description
This issue carries 1 root cause.

Why this is not already covered: the resolved issues 20261115T231550Z-cloudtrail-s3-a-logging-trail-with-a-resources.md, 20261124T224803Z-cloudtrail-s3-a-trail-whose-advanced-event-selector.md, 20261130T022424Z-cloudtrail-s3-trails-with-an-aws-s3-object.md, 20261204T201430Z-cloudtrail-s3-a-logging-trail-with-an-aws--r2.md and 20261206T061242Z-cloudtrail-s3-a-logging-trail-with-an-aws--r3.md all carried this same check id and each claimed the S3 object data-event delivery path had been made to work; all are status fixed, so none of them owns this check any longer, and the replay ends the same way. No call in the scenario is refused, so this is reported as a live convergence/delivery defect, not as a reopened refusal.

Cause 1 of 1: a trail that is created with an S3KeyPrefix, given an accepted AdvancedEventSelectors for S3 object data events, started, and reporting IsLogging=true produces no observable data-event log file in its log bucket inside any window a client can wait on, so the include/exclude semantics of resources.ARN StartsWith + NotStartsWith have no observable effect: the excluding trail and the StartsWith-only control trail are indistinguishable. Failing check id for this cause: cloudtrail__s3.obs-s3-2-arn-prefix-exclusion-withholds-object-data-events.

AWS: Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101) — CreateTrail(Name, S3BucketName required; S3KeyPrefix/IsMultiRegionTrail/IncludeGlobalServiceEvents/TagsList optional) -> TrailARN; PutEventSelectors(TrailName required, EventSelectors | AdvancedEventSelectors) -> TrailARN + the stored selectors, errors InvalidEventSelectorsException (400 InvalidEventSelectors), TrailNotFoundException (404 TrailNotFound); GetEventSelectors -> the stored AdvancedEventSelectors; StartLogging(Name required) -> empty output, errors TrailNotFoundException (404), InvalidTrailNameException (400), ConflictException (409); GetTrailStatus(Name required) -> IsLogging, LatestDeliveryTime, LatestDeliveryError. AdvancedFieldSelector carries Field plus the operator lists Equals/StartsWith/EndsWith/NotEquals/NotStartsWith/NotEndsWith, and the model's own Field doc states the matching contract ("Selectors don't support the use of wildcards like *. To match multiple values with a single condition, you may use StartsWith, EndsWith, NotStartsWith, or NotEndsWith ..."). The DELIVERY and FILTERING behaviour is recorded behavior only (CloudTrail log-file reference; https://docs.aws.amazon.com/awscloudtrail/latest/userguide/filtering-data-events.html): a logging trail with S3KeyPrefix=<p> writes gzipped .json.gz objects under <p>/AWSLogs/<account>/CloudTrail/<region>/<yyyy>/<mm>/<dd>/ whose inflated body is a JSON object with a top-level "Records" list; a matching S3 object-level call appears there with eventSource "s3.amazonaws.com", eventCategory "Data", requestParameters.bucketName and requestParameters.key equal to the addressed bucket/key, and exactly one resources entry of type "AWS::S3::Object" whose ARN is arn:aws:s3:::<bucket>/<key>. A selector whose resources.ARN carries StartsWith [arn:aws:s3:::<bucket>/] and NotStartsWith [arn:aws:s3:::<bucket>/<excluded>/] delivers PutObject/GetObject for keys outside <excluded>/ and NONE for keys under it, while a sibling trail with StartsWith only delivers both. Bucket name, key, excluded prefix, account and region are values taken from the request and the caller's account, not fixed text. No request in the scenario is refused.

Emulator: every configuration call is answered 200 and reports healthy — CreateTrail (twice, prefixes "excl" and "ctrl"), PutEventSelectors (the StartsWith/NotStartsWith field selector is accepted), GetEventSelectors (reads back field-for-field), StartLogging, GetTrailStatus (IsLogging=true) — and the S3 PutObject/GetObject rounds all succeed with the payload read back byte-for-byte, so the calls were delivery-eligible. But the check never clears its grading barrier (one round of five expected records present on the control trail and three on the excluding trail) and is killed: the replay detail is the whole of "Error: Check timed out after 60.0s". Nothing downstream is evaluated: the Data eventCategory, the AWS::S3::Object resources ARN, the eventSource, and the NotStartsWith exclusion itself are all unmeasured. Note for the fixer: after the barrier clears, the check still polls the excluding trail for an absence window of up to 120 s, so prompt delivery is required for this check to reach its verdict at all — if delivery is now working, measure where the harness cap lands before judging the delivery path.

Why: a delivered log file is the only place an S3 object data event is observable, and every configuration surface reports healthy, so a client cannot distinguish "my NotStartsWith exclusion is working" from "nothing is being delivered" — exactly the mistake data-event cost control and audit coverage exist to catch. Security tooling that reads object-level activity out of a trail bucket sees an account with no S3 data-plane activity at all, and a tuned include/exclude selector pair can never be validated against a control trail.

Fix: the CloudTrail trail delivery pipeline in the cloudtrail crate — the S3 log-file writer (gzip a Records batch to <S3KeyPrefix>/AWSLogs/<account>/CloudTrail/<region>/<yyyy>/<mm>/<dd>/ and advance GetTrailStatus.LatestDeliveryTime) and the advanced-event-selector evaluator (resources.ARN StartsWith as an include, NotStartsWith as an exclude, against the matched resource ARN) — plus the S3 side emitting object-level PutObject/GetObject as eventCategory "Data" records carrying requestParameters.bucketName/key and an AWS::S3::Object resources entry. Delivery must be prompt enough that a client's first poll after the call observes it.

Traces: cloudtrail__s3.obs-s3-2-arn-prefix-exclusion-withholds-object-data-events.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### cloudtrail__s3` (4/5, 80%). The check is marked neither ALREADY FILED nor OWNED by an open issue.

[mismatch] cloudtrail__s3.obs-s3-2-arn-prefix-exclusion-withholds-object-data-events
  Error: Check timed out after 60.0s

Expected (AWS):
  - Two trails on one log bucket with distinct S3KeyPrefix ("excl", "ctrl"), each with AdvancedEventSelectors [{Field: eventCategory, Equals: [Data]}, {Field: resources.type, Equals: [AWS::S3::Object]}, <arn field>], both IsLogging=true, each delivering .json.gz objects under <own-prefix>/AWSLogs/<account>/CloudTrail/<region>/<yyyy>/<mm>/<dd>/ whose inflated body carries a top-level "Records" list.
  - Control trail (<arn field> = {resources.ARN, StartsWith: [arn:aws:s3:::<data-bucket>/]}): PutObject and GetObject records for BOTH included/<k> and excluded/<k>, each with eventCategory "Data", eventSource "s3.amazonaws.com", requestParameters.bucketName/key as addressed, and one resources entry {type: "AWS::S3::Object", ARN: arn:aws:s3:::<data-bucket>/<key>}.
  - Excluding trail (same StartsWith PLUS NotStartsWith: [arn:aws:s3:::<data-bucket>/excluded/]): the included/<k> records and the later included/barrier-<k> Put, and NO record for any key under excluded/.

Actual (emulator): all CreateTrail / PutEventSelectors / GetEventSelectors / StartLogging / GetTrailStatus calls answer 200 with IsLogging=true and the selector echoed back, and the five S3 calls per round all succeed, but no round is ever complete on both trails and the check is killed at the harness cap with no assertion evaluated — no log file is observable under either prefix in the window the check polls. No refusal occurs anywhere, so there is no diverging status code, error code or message; the divergence is isolated to data-event recording, advanced-selector evaluation and log-file delivery. Bucket names, account id, region, key tokens and timestamps are per-run values.

## Steps to Reproduce
Against the booted emulator (region/account from sts GetCallerIdentity):
1. s3: CreateBucket <log-bucket> (with CreateBucketConfiguration.LocationConstraint outside us-east-1), PutBucketTagging, and PutBucketPolicy allowing cloudtrail.amazonaws.com s3:GetBucketAcl on arn:aws:s3:::<log-bucket> and s3:PutObject on arn:aws:s3:::<log-bucket>/excl/AWSLogs/<account>/* and .../ctrl/AWSLogs/<account>/* with Condition StringEquals s3:x-amz-acl = bucket-owner-full-control.
2. s3: CreateBucket <data-bucket>.
3. cloudtrail: CreateTrail(Name=<excl-trail>, S3BucketName=<log-bucket>, S3KeyPrefix="excl", IsMultiRegionTrail=false, IncludeGlobalServiceEvents=false); PutEventSelectors(TrailName=<arn>, AdvancedEventSelectors=[{Name="objects-except-excluded-prefix", FieldSelectors=[{Field: eventCategory, Equals: [Data]}, {Field: resources.type, Equals: [AWS::S3::Object]}, {Field: resources.ARN, StartsWith: [arn:aws:s3:::<data-bucket>/], NotStartsWith: [arn:aws:s3:::<data-bucket>/excluded/]}]}]); GetEventSelectors; StartLogging; GetTrailStatus (IsLogging=true).
4. Repeat for a control trail with S3KeyPrefix="ctrl" and the same selector MINUS the NotStartsWith operator.
5. s3: PutObject + GetObject on included/<k>, PutObject + GetObject on excluded/<k>, then PutObject on included/barrier-<k>. All five succeed and the GetObject bodies match.
6. Poll s3 ListObjectsV2 with Prefix="ctrl/AWSLogs/" and Prefix="excl/AWSLogs/", gunzipping every .json.gz and collecting "Records". OBSERVE: no log file is observable for either trail in the window the check polls, so the control trail never proves the excluded calls were delivery-eligible. This is where the check is cut off at the harness cap. Record how long delivery takes, if it happens at all.
7. (Unreachable today) Compare the two record sets: the control trail must hold PutObject/GetObject for excluded/<k> with resources ARN arn:aws:s3:::<data-bucket>/excluded/<k> and eventCategory "Data"; the excluding trail must hold the included/ and barrier records and nothing whose requestParameters.key starts with "excluded/".
8. Re-replay cloudtrail__s3.obs-s3-2-arn-prefix-exclusion-withholds-object-data-events; it must pass before closing.
