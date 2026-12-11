Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.delete-application-version-vanished-source-bundle-rejected
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.delete-application-version-vanished-source-bundle-rejected|run#16|AssertionError|assert status == 404, f"the control bundle should be gone from S3, HeadObject answered {status}"
Issue-Commit: 3af908dbdabb8d6365f130de9a8c9dcadd634cc4

# elasticbeanstalk DeleteApplicationVersion ignores DeleteSourceBundle: the S3 source bundle object survives the delete (1 cause)

> _Note: this issue was identified against the code base at commit `3af908dbdabb8d6365f130de9a8c9dcadd634cc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApplicationVersion

## Description
Cause 1 of 1: DeleteApplicationVersion with DeleteSourceBundle=true removes the application-version record but leaves the source bundle object in the S3 bucket. Failing check ids: elasticbeanstalk.delete-application-version-vanished-source-bundle-rejected.

AWS: Smithy model services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json, DeleteApplicationVersionMessage.DeleteSourceBundle (boolean) is documented as: "Set to true to delete the source bundle from your storage bucket. Otherwise, the application version is deleted only from Elastic Beanstalk and the source bundle remains in Amazon S3." So on AWS, DeleteApplicationVersion(ApplicationName, VersionLabel, DeleteSourceBundle=true) deletes BOTH the version record and the S3 object named by that version's SourceBundle {S3Bucket, S3Key}; a subsequent S3 HeadObject on that bucket/key answers 404 NotFound. The same model binds SourceBundleDeletionException (awsQueryError code SourceBundleDeletionFailure, HTTP 400) to this operation — AWS raises it when the version record is removed but the bundle object cannot be deleted, with the message template "Application version deleted but unable to delete S3 source bundle: <s3 reason>" (fixed text "Application version deleted but unable to delete S3 source bundle: " plus the S3 failure reason, e.g. "Not Found", optionally followed by a per-call parenthetical of S3 request details that is not part of the template). With DeleteSourceBundle omitted or false, the object must survive.

Emulator: the version record is removed (the label no longer lists in DescribeApplicationVersions, which the check asserted and passed), but the bundle object is untouched. In the replay, after create_bucket + put_object of key "control/bundle.zip", CreateApplicationVersion with SourceBundle={S3Bucket: <bucket>, S3Key: "control/bundle.zip"}, then DeleteApplicationVersion(DeleteSourceBundle=True), S3 HeadObject on that same bucket/key still answers HTTP 200 instead of 404: "AssertionError: the control bundle should be gone from S3, HeadObject answered 200". The flag is accepted and silently ignored — the delete still returns 2xx.

Why: a client that uses DeleteSourceBundle=true to reclaim storage keeps paying for every orphaned bundle and sees stale objects where AWS leaves none; cleanup code that asserts the object is gone (or lists the bucket expecting it empty) fails against the emulator. Hypothesis: because the emulator never attempts the S3 delete at all, the modeled SourceBundleDeletionException / SourceBundleDeletionFailure (400) refusal for a vanished bundle object can never be produced either — the check's later steps that exercise that refusal were never reached because this assertion aborted first, so that part is unverified and should be checked alongside the fix.

Fix: the DeleteApplicationVersion handler in the elasticbeanstalk service crate — when DeleteSourceBundle is true it must, after removing the version record, delete the object identified by the stored SourceBundle (S3Bucket/S3Key) from the emulator's S3 state, and map a failed object delete to SourceBundleDeletionException (HTTP 400, code SourceBundleDeletionFailure) with the message template above while still leaving the version record removed. When the flag is absent or false the object must be left in place.

Traces: elasticbeanstalk.delete-application-version-vanished-source-bundle-rejected (assertion at check line 96/1023 of the replayed source: HeadObject answered 200, expected 404).

## Evidence
Check: elasticbeanstalk.delete-application-version-vanished-source-bundle-rejected [mismatch]

Expected (AWS): DeleteApplicationVersion(ApplicationName=<app>, VersionLabel="control", DeleteSourceBundle=True) removes the version AND the S3 object at {S3Bucket: <bucket>, S3Key: "control/bundle.zip"}; S3 HeadObject on that key then answers 404 (NoSuchKey/NotFound). Smithy: DeleteApplicationVersionMessage.DeleteSourceBundle doc — "Set to true to delete the source bundle from your storage bucket. Otherwise ... the source bundle remains in Amazon S3." Related modeled error: SourceBundleDeletionException -> awsQueryError SourceBundleDeletionFailure, HTTP 400, message "Application version deleted but unable to delete S3 source bundle: <reason>".

Actual (emulator): the DeleteApplicationVersion call returns success and the version label no longer lists, but S3 HeadObject on the same bucket/key answers HTTP 200. Replay output:
  File "check_elasticbeanstalk_delete_application_version_vanished_source_bundle_rejected.py", line 96, in run
    assert status == 404, f"the control bundle should be gone from S3, HeadObject answered {status}"
  AssertionError: the control bundle should be gone from S3, HeadObject answered 200

Bucket names, keys and application/version names above are per-run values from the request; the requirement is that the object named by the version's stored SourceBundle is gone.

## Steps to Reproduce
1. s3 CreateBucket <bucket> (with CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. s3 PutObject Bucket=<bucket> Key=control/bundle.zip Body=<minimal zip>.
3. elasticbeanstalk CreateApplication ApplicationName=<app>.
4. elasticbeanstalk CreateApplicationVersion ApplicationName=<app> VersionLabel=control SourceBundle={S3Bucket:<bucket>,S3Key:control/bundle.zip}.
5. elasticbeanstalk DeleteApplicationVersion ApplicationName=<app> VersionLabel=control DeleteSourceBundle=true.
6. s3 HeadObject Bucket=<bucket> Key=control/bundle.zip.
   Expected: 404 (object deleted with the version). Observed: 200 (object still present).
7. Follow-up to verify with the fix: delete the object out from under a registered version, then DeleteApplicationVersion(..., DeleteSourceBundle=true) must answer HTTP 400 SourceBundleDeletionFailure "Application version deleted but unable to delete S3 source bundle: Not Found" while the version record is still removed and its label reusable.
