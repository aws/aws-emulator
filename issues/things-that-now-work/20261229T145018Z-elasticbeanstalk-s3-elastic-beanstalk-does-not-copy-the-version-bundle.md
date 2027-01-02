Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk__s3.eb-environment-deploys-copy-the-version-bundle-into-the-storage-bucket elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected
Issue-Key: elasticbeanstalk__s3.eb-environment-deploys-copy-the-version-bundle-into-the-storage-bucket|run#39|AssertionError|assert found == [f"{prefix}_runtime/_versions/{app}/first"], (
Issue-Key: elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected|_refusal#26|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {result!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# Elastic Beanstalk does not copy the version bundle into the storage bucket and accepts an SSE-C sealed bundle

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplicationVersion

## Description
Two net-new root causes in the application-version / environment-deploy S3 path.

Cause 1 of 2: deploying an environment never copies the version's source bundle into the Elastic Beanstalk storage bucket.
AWS: when an environment is deployed from an application version, Elastic Beanstalk copies the source bundle into its per-account storage bucket (elasticbeanstalk-<region>-<account>) under the environment's prefix, so an object holding the bundle's bytes appears there. Smithy: CreateApplicationVersion carries SourceBundle{S3Bucket,S3Key}, CreateStorageLocation names the storage bucket; the copy is recorded behavior only.
Emulator: no object under the environment's prefix of the storage bucket holds the bundle — the listing is empty.
Why: a client that reads or audits the deployed bundle from the storage bucket (or expects it to survive deletion of the upload bucket) finds nothing.
Fix: the environment-deploy path in the elasticbeanstalk handler/state — perform the bundle copy into the storage bucket.
Traces: elasticbeanstalk__s3.eb-environment-deploys-copy-the-version-bundle-into-the-storage-bucket.

Cause 2 of 2: CreateApplicationVersion accepts a source bundle stored with SSE-C.
AWS: a source bundle sealed with a customer-provided key (SSE-C) cannot be read by the service, and CreateApplicationVersion is refused with a 400 whose error names the unreadable source bundle, rather than storing an UNPROCESSED version.
Emulator: the call answers 200 with an ApplicationVersion whose Status is UNPROCESSED.
Why: the client never learns the bundle is unreadable; the version sits UNPROCESSED forever with no error to act on.
Fix: the CreateApplicationVersion handler's source-bundle pre-flight — attempt the read and refuse when the object requires SSE-C key material.
Traces: elasticbeanstalk__s3.eb-version-from-a-customer-key-sealed-bundle-rejected.

## Evidence
eb-environment-deploys-copy-the-version-bundle-into-the-storage-bucket: AssertionError: no object under the environment's prefix of elasticbeanstalk-<region>-<account> holds the first bundle; keys: [].
eb-version-from-a-customer-key-sealed-bundle-rejected: AssertionError: the call was expected to be refused but answered {'ApplicationVersion': {... 'Status': 'UNPROCESSED'}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.

## Steps to Reproduce
1. Upload a bundle to S3, CreateApplicationVersion from it, and deploy an environment; list the elasticbeanstalk-<region>-<account> bucket under the environment prefix — it is empty.
2. PutObject a bundle with SSE-C (x-amz-server-side-encryption-customer-algorithm AES256) and call CreateApplicationVersion naming it; observe HTTP 200 with Status UNPROCESSED instead of a refusal.
